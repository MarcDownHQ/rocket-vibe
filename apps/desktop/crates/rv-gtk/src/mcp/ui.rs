use std::io;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::glib;
use serde_json::{Value, json};

use super::{Handler, Phase, Server, text_result};

const TIMEOUT: Duration = Duration::from_secs(10);

struct Request {
    deadline: Instant,
    params: Value,
    reply: mpsc::Sender<Result<Value, &'static str>>,
}

struct Controls(async_channel::Sender<Request>);

impl Handler for Controls {
    const INSTRUCTIONS: &'static str = "Inspect the GTK window with ui_snapshot. Use IDs from the latest snapshot. Use only test data. UI actions can send messages when connected.";

    fn list(&self) -> Vec<Value> {
        let id = json!({"type":"integer","minimum":1});
        let tool = |name: &str, description: &str, properties: Value| {
            let required = properties.as_object().unwrap().keys().collect::<Vec<_>>();
            json!({"name":name, "description":description, "inputSchema":{
                "type":"object","properties":properties,"required":required,"additionalProperties":false
            }})
        };
        vec![
            tool("ui_snapshot", "List mapped GTK controls, labels, values and window-relative bounds.", json!({})),
            tool("ui_screenshot", "Render the active GTK window as a PNG.", json!({})),
            tool("ui_click", "Activate a button, checkbox, row or entry by ID.", json!({"id":id})),
            tool(
                "ui_fill",
                "Focus a field and replace its text. Empty text clears it.",
                json!({"id":id,"text":{"type":"string","maxLength":32768}}),
            ),
            tool(
                "ui_select",
                "Select a dropdown option by zero-based index.",
                json!({"id":id,"index":{"type":"integer","minimum":0}}),
            ),
        ]
    }

    fn call(&mut self, params: &Value) -> Result<Value, &'static str> {
        let spec = self.list().into_iter().find(|t| t["name"] == params["name"]).ok_or("Unknown tool")?;
        let fields = spec["inputSchema"]["properties"].as_object().unwrap();
        let empty = json!({});
        let args = params.get("arguments").unwrap_or(&empty).as_object().ok_or("Invalid arguments")?;
        if fields.len() != args.len() || !fields.keys().all(|k| args.contains_key(k)) {
            return Err("Missing or unexpected argument");
        }
        let (reply, result) = mpsc::channel();
        self.0
            .try_send(Request { params: params.clone(), reply, deadline: Instant::now() + TIMEOUT })
            .map_err(|_| "Window busy or closed")?;
        let result = result.recv_timeout(TIMEOUT).unwrap_or(Err("Window did not respond"));
        Ok(result.unwrap_or_else(|message| text_result(true, message)))
    }
}

pub fn install(app: &adw::Application) {
    let (sender, receiver) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let mut server = Server { phase: Phase::New, handler: Controls(sender) };
        let _ = server.serve(io::stdin().lock(), io::stdout().lock());
    });
    let app = app.clone();
    glib::spawn_future_local(async move {
        let mut widgets = Widgets::default();
        while let Ok(request) = receiver.recv().await {
            glib::timeout_future(Duration::from_millis(100)).await;
            if Instant::now() >= request.deadline {
                continue;
            }
            let response = app
                .active_window()
                .ok_or("No active GTK window")
                .and_then(|window| widgets.run(&window, &request.params));
            let _ = request.reply.send(response);
        }
        app.quit();
    });
}

#[derive(Default)]
struct Widgets {
    first: u64,
    targets: Vec<glib::WeakRef<gtk::Widget>>,
}

impl Widgets {
    fn run(&mut self, window: &gtk::Window, params: &Value) -> Result<Value, &'static str> {
        let name = params["name"].as_str().ok_or("Missing name")?;
        if name == "ui_snapshot" {
            self.first += self.targets.len() as u64 + 1;
            self.targets.clear();
            let mut controls = Vec::new();
            self.visit(window.upcast_ref(), window, &mut controls, None);
            let result = json!({"width":window.width(),"height":window.height(),"controls":controls,"truncated":controls.len() == 500});
            return Ok(text_result(false, &result.to_string()));
        }
        if name == "ui_screenshot" {
            return screenshot(window);
        }
        let args = &params["arguments"];
        let widget = args["id"]
            .as_u64()
            .and_then(|id| id.checked_sub(self.first))
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| self.targets.get(index))
            .and_then(glib::WeakRef::upgrade)
            .filter(|w| w.is_mapped() && w.is_sensitive() && w.is_ancestor(window))
            .ok_or("Stale or disabled control. Take a new snapshot.")?;
        match name {
            "ui_click" => {
                if let Some(button) = widget.downcast_ref::<gtk::Button>() {
                    button.emit_clicked();
                } else if let Some(menu) = widget.downcast_ref::<gtk::MenuButton>() {
                    menu.popup();
                } else if !widget.activate() {
                    return Err("Control cannot be activated");
                }
            }
            "ui_fill" => {
                let text = args["text"]
                    .as_str()
                    .filter(|s| !s.contains('\0') && s.chars().count() <= 32768)
                    .ok_or("Invalid text")?;
                if let Some(entry) = widget.downcast_ref::<gtk::Editable>().filter(|e| e.is_editable()) {
                    widget.grab_focus();
                    entry.set_text(text);
                    entry.set_position(-1);
                } else if let Some(view) = widget.downcast_ref::<gtk::TextView>().filter(|v| v.is_editable()) {
                    widget.grab_focus();
                    view.buffer().set_text(text);
                } else {
                    return Err("Control is not editable");
                }
            }
            "ui_select" => {
                let list = widget.downcast_ref::<gtk::DropDown>().ok_or("Expected a dropdown")?;
                let count = list.model().map_or(0, |model| model.n_items());
                let index = args["index"].as_u64().filter(|&n| n < u64::from(count)).ok_or("Invalid option")?;
                list.set_selected(index as u32);
            }
            _ => return Err("Unknown tool"),
        }
        Ok(text_result(false, "OK"))
    }

    fn visit(
        &mut self,
        widget: &gtk::Widget,
        window: &gtk::Window,
        controls: &mut Vec<Value>,
        mut parent: Option<u64>,
    ) {
        if !widget.is_mapped() || controls.len() >= 500 {
            return;
        }
        if let Some(mut item) = describe(widget) {
            let id = self.first + self.targets.len() as u64;
            item["id"] = json!(id);
            item["parentId"] = json!(parent);
            parent = Some(id);
            item["type"] = json!(widget.type_().name());
            item["enabled"] = json!(widget.is_sensitive());
            item["focused"] = json!(widget.has_focus());
            if let Some(bounds) = widget.compute_bounds(window) {
                item["bounds"] = json!([bounds.x(), bounds.y(), bounds.width(), bounds.height()]);
            }
            if let Some(tooltip) = widget.tooltip_text() {
                item["tooltip"] = json!(tooltip.as_str());
            }
            self.targets.push(widget.downgrade());
            controls.push(item);
        }
        if widget.is::<gtk::Editable>() || widget.is::<gtk::DropDown>() {
            return;
        }
        let mut child = widget.first_child();
        while let Some(w) = child {
            child = w.next_sibling();
            self.visit(&w, window, controls, parent);
        }
    }
}

fn describe(widget: &gtk::Widget) -> Option<Value> {
    let short = |text: &str| text.chars().take(500).collect::<String>();
    if let Some(entry) = widget.downcast_ref::<gtk::Editable>() {
        let plain = widget.downcast_ref::<gtk::Entry>().is_some_and(gtk::prelude::EntryExt::is_visible);
        let hint = widget.downcast_ref::<gtk::Entry>().and_then(|e| e.placeholder_text());
        return Some(json!({"placeholder":hint.as_deref(),"value":plain.then(|| short(&entry.text()))}));
    }
    if let Some(view) = widget.downcast_ref::<gtk::TextView>() {
        let buffer = view.buffer();
        let start = buffer.start_iter();
        let mut end = start;
        end.forward_chars(500);
        return Some(json!({"value":buffer.text(&start,&end,false).as_str()}));
    }
    if let Some(label) = widget.downcast_ref::<gtk::Label>() {
        return Some(json!({"label":short(&label.text())}));
    }
    if let Some(button) = widget.downcast_ref::<gtk::Button>() {
        return Some(json!({"label":button.label().as_deref(),"icon":button.icon_name().as_deref()}));
    }
    if let Some(check) = widget.downcast_ref::<gtk::CheckButton>() {
        return Some(json!({"label":check.label().as_deref(),"checked":check.is_active()}));
    }
    if let Some(dropdown) = widget.downcast_ref::<gtk::DropDown>() {
        let model = dropdown.model()?;
        let options: Vec<_> = (0..model.n_items().min(100))
            .map(|i| model.item(i)?.downcast::<gtk::StringObject>().ok().map(|s| short(&s.string())))
            .collect();
        return Some(json!({"index":dropdown.selected(),"options":options}));
    }
    if let Some(toggle) = widget.downcast_ref::<gtk::Switch>() {
        return Some(json!({"checked":toggle.is_active()}));
    }
    (widget.is::<gtk::ListBoxRow>() || widget.is::<gtk::MenuButton>()).then(|| json!({}))
}

fn screenshot(window: &gtk::Window) -> Result<Value, &'static str> {
    let snapshot = gtk::Snapshot::new();
    gtk::WidgetPaintable::new(Some(window)).snapshot(&snapshot, window.width() as f64, window.height() as f64);
    let node = snapshot.to_node().ok_or("Window not rendered yet")?;
    let renderer = window.renderer().ok_or("No window renderer")?;
    let bytes = renderer.render_texture(&node, None).save_to_png_bytes();
    Ok(json!({"content":[{"type":"image","mimeType":"image/png","data":glib::base64_encode(&bytes).as_str()}]}))
}
