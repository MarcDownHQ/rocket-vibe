use crate::{i18n::t, on_tokio, secrets};
use adw::prelude::*;
use futures_util::{
    FutureExt,
    future::{LocalBoxFuture, Shared},
};
use gtk::glib;
use rv_core::{
    session::SessionInfo,
    store::MessageRow,
    translation::{CustomAction, Settings, Translation, account},
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

mod conversation;
pub mod draft;
pub use conversation::room_controls;

#[derive(Clone, PartialEq, Eq, Hash)]
struct Message {
    owner: String,
    room: String,
    id: String,
    text: String,
    action: String,
}
impl Message {
    fn for_action(&self, name: &str) -> Self {
        Self { action: name.into(), ..self.clone() }
    }

    fn new(info: &SessionInfo, row: &MessageRow) -> Option<Self> {
        if row.outbox_status.is_some() || row.system_type.is_some() || row.encrypted_raw.is_some() || row.form.is_some()
        {
            return None;
        }
        Some(Self {
            owner: account(info),
            action: String::new(),
            room: row.rid.clone(),
            id: row.id.clone(),
            text: rv_core::actions::copyable_text(row.text.as_deref())?.to_owned(),
        })
    }
}

#[derive(Clone)]
enum Output {
    Loading(Rc<()>),
    Hidden,
    Failed,
    Ready(Translation),
    Custom(String),
}
#[derive(Default)]
struct State {
    hidden: std::collections::HashSet<(String, String)>,
    configs: HashMap<String, Settings>,
    loading: HashMap<String, Shared<LocalBoxFuture<'static, Settings>>>,
    rows: Vec<(Message, glib::WeakRef<gtk::Box>)>,
    cache: HashMap<Message, Output>,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}

pub fn forget(info: &SessionInfo) {
    let owner = account(info);
    STATE.with_borrow_mut(|s| {
        s.configs.remove(&owner);
        s.hidden.retain(|(id, _)| id != &owner);
        s.rows.retain(|(m, _)| m.owner != owner);
        s.cache.retain(|m, _| m.owner != owner);
    });
}
fn available(p: Settings) -> Settings {
    if p.provider == "experimental" && !crate::experimental_preview::enabled() {
        Settings { actions: p.actions, ..Settings::default() }
    } else {
        p
    }
}
async fn load(owner: &str) -> Settings {
    if let Some(p) = STATE.with_borrow(|s| s.configs.get(owner).cloned()) {
        return available(p);
    }
    let pending = STATE.with_borrow_mut(|s| {
        s.loading
            .entry(owner.to_owned())
            .or_insert_with(|| {
                let id = owner.to_owned();
                on_tokio(async move { secrets::translation(&id).await }).boxed_local().shared()
            })
            .clone()
    });
    let p = available(pending.await);
    STATE.with_borrow_mut(|s| {
        s.loading.remove(owner);
        s.configs.entry(owner.to_owned()).or_insert(p).clone()
    })
}
async fn save(owner: String, p: Settings) -> bool {
    let (id, settings) = (owner.clone(), p.clone());
    if !p.valid() || !on_tokio(async move { secrets::save_translation(&id, &settings).await }).await {
        return false;
    }
    let rows = STATE.with_borrow_mut(|s| {
        let mut old = s.configs.insert(owner.clone(), p.clone()).unwrap_or_default();
        let actions = std::mem::replace(&mut old.actions, p.actions.clone());
        let rules = std::mem::replace(&mut old.rules, p.rules.clone());
        s.cache.retain(|m, v| {
            if m.owner != owner {
                return true;
            }
            if m.action.is_empty() {
                return old == p && (rules.get(&m.room) == p.rules.get(&m.room) || matches!(v, Output::Ready(_)));
            }
            let (Some(before), Some(after)) = (actions.get(&m.action), p.actions.get(&m.action)) else { return false };
            before.rules.get(&m.room) == after.rules.get(&m.room) || !matches!(v, Output::Loading(_))
        });
        s.rows.clone()
    });
    for (m, w) in rows {
        if m.owner == owner
            && let Some(widget) = w.upgrade()
        {
            draw(&m, &widget);
            automatic(&m, &widget, None);
        }
    }
    true
}

fn update(m: &Message, value: Output) {
    let row = m.for_action("");
    let rows = STATE.with_borrow_mut(|s| {
        if s.cache.len() >= 256
            && !s.cache.contains_key(m)
            && let Some(key) = s.cache.keys().next().cloned()
        {
            s.cache.remove(&key);
        }
        s.cache.insert(m.clone(), value);
        s.rows.iter().filter(|(k, _)| k == &row).filter_map(|(_, w)| w.upgrade()).collect::<Vec<_>>()
    });
    for widget in rows {
        draw(&row, &widget);
    }
}
pub fn visible(scroll: &gtk::ScrolledWindow) {
    let rows = STATE.with_borrow(|s| {
        s.rows
            .iter()
            .filter(|(m, _)| {
                s.configs.get(&m.owner).is_some_and(|p| {
                    p.rules.contains_key(&m.room) || p.actions.values().any(|a| a.rules.contains_key(&m.room))
                })
            })
            .cloned()
            .collect::<Vec<_>>()
    });
    for (m, weak) in rows {
        if let Some(slot) = weak.upgrade() {
            automatic(&m, &slot, Some(scroll));
        }
    }
}

fn automatic(m: &Message, slot: &gtk::Box, viewport: Option<&gtk::ScrolledWindow>) {
    if !slot.is_mapped() {
        return;
    }
    let Some(scroll) = slot.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>() else {
        return;
    };
    if viewport.is_some_and(|v| v != &scroll) {
        return;
    }
    if slot
        .parent()
        .and_then(|row| row.compute_bounds(&scroll))
        .is_some_and(|r| r.height() > 0.0 && r.y() < scroll.height() as f32 && r.y() + r.height() > 0.0)
    {
        let pending = STATE.with_borrow(|s| {
            let Some(p) = s.configs.get(&m.owner) else { return Vec::new() };
            let mut list = Vec::new();
            if p.rules.contains_key(&m.room)
                && !s.hidden.contains(&(m.owner.clone(), m.room.clone()))
                && !s.cache.contains_key(m)
                && (p.provider != "experimental" || crate::experimental_preview::enabled())
            {
                list.push(m.clone());
            }
            for (name, a) in &p.actions {
                if a.matches(&m.room, &m.text) {
                    let key = m.for_action(name);
                    if !s.cache.contains_key(&key) {
                        list.push(key);
                    }
                }
            }
            list
        });
        for key in pending {
            run(key, None, true);
        }
    }
}
fn pending(m: &Message, token: &Rc<()>) -> bool {
    STATE.with_borrow(|s| matches!(s.cache.get(m),Some(Output::Loading(current)) if Rc::ptr_eq(token,current)))
}
fn run(m: Message, target: Option<String>, auto: bool) {
    let token = Rc::new(());
    update(&m, Output::Loading(token.clone()));
    glib::spawn_future_local(async move {
        let p = load(&m.owner).await;
        if !m.action.is_empty() {
            let Some(a) = p.actions.get(&m.action).cloned() else { return };
            let (words, room) = (m.text.clone(), m.room.clone());
            let result = on_tokio(async move { a.run(&words, auto.then_some(room.as_str())).await }).await;
            if pending(&m, &token) {
                update(&m, result.map_or(Output::Failed, Output::Custom));
            }
            return;
        }
        if auto && (!p.rules.contains_key(&m.room) || conversation::hidden(&m.owner, &m.room)) {
            if pending(&m, &token) {
                STATE.with_borrow_mut(|s| s.cache.remove(&m));
            }
            return;
        }
        let mut request = p.clone();
        if let Some(target) = target {
            request.target = target;
        }
        let words = m.text.clone();
        let allow = request.provider == "experimental" && crate::experimental_preview::enabled();
        let result = on_tokio(async move { request.translate(&words, allow).await }).await;
        if !pending(&m, &token) {
            return;
        }
        update(
            &m,
            match result {
                Some(v) if auto && p.rules.get(&m.room) != Some(&v.source) => Output::Hidden,
                Some(v) => Output::Ready(v),
                None => Output::Failed,
            },
        );
    });
}
fn action(label: &str, f: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = gtk::Button::builder().label(label).css_classes(["flat"]).build();
    b.connect_clicked(f);
    b
}
fn line(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .xalign(0.)
        .build()
}
fn draw(m: &Message, slot: &gtk::Box) {
    while let Some(c) = slot.first_child() {
        slot.remove(&c);
    }
    let p = STATE.with_borrow(|s| s.configs.get(&m.owner).cloned().unwrap_or_default());
    if !conversation::hidden(&m.owner, &m.room) {
        draw_result(m, slot, p.clone());
    }
    for name in p.actions.keys() {
        draw_result(&m.for_action(name), slot, p.clone());
    }
}

fn provider_name(p: &Settings) -> &'static str {
    match p.provider.as_str() {
        "experimental" => "Google Translate (experimental)",
        "google" => "Google Cloud Translation",
        "libre" => "LibreTranslate",
        _ => "OpenAI compatible",
    }
}

fn draw_result(m: &Message, slot: &gtk::Box, p: Settings) {
    let result = STATE.with_borrow(|s| s.cache.get(m).cloned());
    let Some(v) = result else { return };
    let bar = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(6).build();
    let custom = !m.action.is_empty();
    if custom && !matches!(v, Output::Hidden) {
        slot.append(&line(&m.action));
    }
    match v {
        Output::Hidden => return,
        Output::Loading(_) => {
            let progress = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            progress.append(&gtk::Spinner::builder().spinning(true).build());
            progress.append(&gtk::Label::new(Some(t(if custom { "tr.running" } else { "tr.loading" }))));
            progress.add_css_class("dim-label");
            slot.append(&progress);
            return;
        }
        Output::Failed => {
            slot.append(&line(if custom {
                t("tr.actionFailed")
            } else if p.provider == "off" {
                t("tr.setup")
            } else {
                t("tr.failed")
            }));
            let msg = m.clone();
            bar.insert(&action(t("tr.retry"), move |_| run(msg.clone(), None, false)), -1);
        }
        Output::Custom(text) => {
            slot.append(&line(&text));
            bar.insert(&action(t("actions.copy"), move |b| b.clipboard().set_text(&text)), -1);
            let Some(a) = p.actions.get(&m.action) else { return };
            if a.rules.contains_key(&m.room) {
                bar.insert(&remove_button(&m.owner, &m.action, Some(&m.room)), -1);
            } else {
                let (msg, original) = (m.clone(), a.clone());
                let fields = gtk::Box::new(gtk::Orientation::Vertical, 4);
                fields.append(&line(&format!("{} · {}", a.endpoint, t("tr.actionNotice"))));
                let filter = gtk::Entry::builder().placeholder_text(t("tr.filter")).build();
                fields.append(&filter);
                let panel = fields.clone();
                fields.append(&action(t("tr.save"), move |b| {
                    let (msg, expected, filter, b) =
                        (msg.clone(), original.clone(), filter.text().trim().to_owned(), b.clone());
                    glib::spawn_future_local(async move {
                        let mut p = load(&msg.owner).await;
                        let Some(a) = p.actions.get_mut(&msg.action) else { return };
                        if *a != expected {
                            return;
                        }
                        a.rules.insert(msg.room, filter);
                        if !save(msg.owner, p).await {
                            b.set_label(t("tr.actionFailed"));
                        }
                    });
                }));
                fields.set_visible(false);
                bar.insert(&action(t("tr.runHere"), move |_| panel.set_visible(!panel.is_visible())), -1);
                slot.append(&fields);
            }
        }
        Output::Ready(v) => {
            let provider = provider_name(&p);
            let translated = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let text = line(&v.text);
            text.add_css_class("dim-label");
            translated.set_halign(gtk::Align::Start);
            translated.append(&text);
            translated.append(&translation_menu(m, v, provider));
            slot.append(&translated);
            return;
        }
    }
    let msg = m.clone();
    bar.insert(&action(t("tr.hide"), move |_| update(&msg, Output::Hidden)), -1);
    slot.append(&bar);
}
fn translation_menu(m: &Message, v: Translation, provider: &str) -> gtk::MenuButton {
    let menu = gtk::gio::Menu::new();
    let actions = gtk::gio::SimpleActionGroup::new();
    let more = gtk::MenuButton::builder()
        .icon_name("view-more-horizontal-symbolic")
        .tooltip_text(format!("{} → {} · {provider}", v.source, v.target))
        .css_classes(["flat", "compact"])
        .valign(gtk::Align::Start)
        .build();
    let add = |name: &str, label: &str, activate: Box<dyn Fn(&gtk::MenuButton)>| {
        let item = gtk::gio::SimpleAction::new(name, None);
        let parent = more.downgrade();
        item.connect_activate(move |_, _| {
            if let Some(parent) = parent.upgrade() {
                parent.popdown();
                activate(&parent);
            }
        });
        actions.add_action(&item);
        menu.append(Some(t(label)), Some(&format!("result.{name}")));
    };
    add("copy", "tr.copyTranslation", Box::new(move |b| b.clipboard().set_text(&v.text)));
    let msg = m.clone();
    add(
        "change",
        "tr.to",
        Box::new(move |parent| {
            let dialog = adw::AlertDialog::builder().heading(t("tr.into")).build();
            let code = adw::EntryRow::builder().title(t("tr.target")).text(&v.target).build();
            let group = adw::PreferencesGroup::new();
            group.add(&code);
            dialog.set_extra_child(Some(&group));
            dialog.add_response("cancel", t("tr.cancel"));
            dialog.set_close_response("cancel");
            dialog.add_response("translate", t("tr.translate"));
            dialog.set_default_response(Some("translate"));
            dialog.set_response_appearance("translate", adw::ResponseAppearance::Suggested);
            let weak = dialog.downgrade();
            code.connect_changed(move |row| {
                if let Some(d) = weak.upgrade() {
                    d.set_response_enabled(
                        "translate",
                        rv_core::translation::language(&row.text().trim().to_lowercase()),
                    );
                }
            });
            let (msg, entry) = (msg.clone(), code.clone());
            dialog.connect_response(Some("translate"), move |_, _| {
                run(msg.clone(), Some(entry.text().trim().to_lowercase()), false);
            });
            crate::widgets::present(&dialog, Some(parent));
            code.grab_focus();
        }),
    );
    let msg = m.clone();
    add("hide", "tr.hideTranslation", Box::new(move |_| update(&msg, Output::Hidden)));
    more.insert_action_group("result", Some(&actions));
    more.set_menu_model(Some(&menu));
    more
}

pub fn attach(column: &gtk::Box, info: &SessionInfo, row: &MessageRow) {
    let Some(m) = Message::new(info, row) else {
        return;
    };
    let slot = gtk::Box::new(gtk::Orientation::Vertical, 3);
    STATE.with_borrow_mut(|s| {
        s.rows.retain(|(_, w)| w.upgrade().is_some());
        s.rows.push((m.clone(), slot.downgrade()));
    });
    draw(&m, &slot);
    slot.connect_map(move |widget| {
        let (w, msg) = (widget.downgrade(), m.clone());
        glib::spawn_future_local(async move {
            load(&msg.owner).await;
            if let Some(slot) = w.upgrade() {
                automatic(&msg, &slot, None);
            }
        });
    });
    column.append(&slot);
}
pub fn menu(column: &gtk::Box, popover: &gtk::Popover, info: &SessionInfo, row: &MessageRow) {
    let Some(m) = Message::new(info, row) else {
        return;
    };
    let (parent, weak, msg) = (column.downgrade(), popover.downgrade(), m.clone());
    glib::spawn_future_local(async move {
        let p = load(&msg.owner).await;
        let Some(parent) = parent.upgrade() else { return };
        for name in p.actions.keys() {
            let (key, weak) = (msg.for_action(name), weak.clone());
            parent.append(&action(name, move |_| {
                if let Some(pop) = weak.upgrade() {
                    pop.popdown();
                }
                run(key.clone(), None, false);
            }));
        }
    });
    let pop = popover.downgrade();
    let hidden = conversation::hidden(&m.owner, &m.room);
    column.append(&action(t(if hidden { "tr.showAll" } else { "tr.translate" }), move |_| {
        if let Some(pop) = pop.upgrade() {
            pop.popdown();
        }
        if hidden {
            conversation::set_hidden(&m.owner, &m.room, false);
        } else {
            run(m.clone(), None, false);
        }
    }));
}

fn stop_button(label: &str, owner: &str, room: &str, group: Option<&adw::PreferencesGroup>) -> gtk::Button {
    let (owner, room) = (owner.to_owned(), room.to_owned());
    let group = group.map(|g| g.downgrade());
    action(label, move |button| {
        let (owner, room, button) = (owner.clone(), room.clone(), button.clone());
        let controls = group
            .as_ref()
            .and_then(|g| g.upgrade())
            .map(|g| g.upcast::<gtk::Widget>())
            .unwrap_or_else(|| button.clone().upcast());
        controls.set_sensitive(false);
        glib::spawn_future_local(async move {
            let mut next = load(&owner).await;
            next.rules.remove(&room);
            if save(owner, next).await {
                button.set_visible(false);
            } else {
                button.set_label(t("tr.failed"));
            }
            controls.set_sensitive(true);
        });
    })
}

fn feedback() -> gtk::Label {
    let label = line("");
    label.set_selectable(false);
    label.set_visible(false);
    label.connect_label_notify(|label| label.set_visible(!label.label().is_empty()));
    label
}

fn provider_row(names: &gtk::StringList, selected: u32) -> adw::ComboRow {
    let provider =
        adw::ComboRow::builder().title(t("tr.provider")).use_subtitle(true).model(names).selected(selected).build();
    let choices = gtk::SignalListItemFactory::new();
    let checked = gtk::ClosureExpression::new::<bool>(
        [gtk::ListItem::this_expression("position"), provider.property_expression_weak("selected")],
        glib::closure_local!(|_: gtk::ListItem, position: u32, selected: u32| position == selected),
    );
    choices.connect_setup(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("provider choice");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let label = gtk::Label::builder().wrap(true).xalign(0.0).hexpand(true).build();
        let name = gtk::ListItem::this_expression("item").chain_property::<gtk::StringObject>("string");
        name.bind(&label, "label", Some(item));
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        checked.bind(&check, "visible", Some(item));
        row.append(&label);
        row.append(&check);
        item.set_child(Some(&row));
    });
    provider.set_list_factory(Some(&choices));
    provider
}

pub fn settings(info: &SessionInfo) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder().title(t("tr.name")).description(t("tr.consent")).build();
    page.add(&group);
    let owner = account(info);
    custom_settings(&page, &owner);
    glib::spawn_future_local(async move {
        let p = load(&owner).await;
        let ids = ["off", "libre", "google", "openai", "experimental"];
        let names =
            gtk::StringList::new(&[t("tr.off"), "LibreTranslate", "Google Cloud Translation", "OpenAI compatible"]);
        if crate::experimental_preview::enabled() {
            names.append("Google Translate (experimental)");
        }
        let provider = provider_row(&names, ids.iter().position(|v| *v == p.provider).unwrap_or(0) as u32);
        group.add(&provider);
        let entry = |title: &str, value: &str| {
            let row = adw::EntryRow::builder().title(t(title)).text(value).build();
            group.add(&row);
            row
        };
        let target = entry("tr.target", &p.target);
        let endpoint = entry("tr.url", &p.endpoint);
        let model = entry("tr.model", &p.model);
        let key = adw::PasswordEntryRow::builder().title(t("tr.key")).text(&p.key).build();
        group.add(&key);
        let secret = key.clone();
        endpoint.connect_changed(move |_| secret.set_text(""));
        let (url, secret, ai, language) = (endpoint.clone(), key.clone(), model.clone(), target.clone());
        let warning = line(t("tr.experimental"));
        group.add(&warning);
        let adapt = move |row: &adw::ComboRow| {
            let v = row.selected();
            language.set_visible(v != 0);
            url.set_visible(v == 1 || v == 3);
            secret.set_visible((1..=3).contains(&v));
            warning.set_visible(v == 4);
            ai.set_visible(v == 3);
        };
        adapt(&provider);
        let (url, secret) = (endpoint.clone(), key.clone());
        provider.connect_selected_notify(move |row| {
            adapt(row);
            secret.set_text("");
            url.set_text("");
        });
        let status = feedback();
        let buttons = adw::ExpanderRow::builder().title(t("tr.auto")).build();
        for (room, source) in &p.rules {
            buttons.add_row(&stop_button(&format!("{} · {source} · {room}", t("tr.stop")), &owner, room, Some(&group)));
        }
        buttons.set_visible(!p.rules.is_empty());
        group.add(&buttons);
        let notice = status.clone();
        let submit = gtk::Button::builder()
            .label(t("tr.save"))
            .valign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .build();
        group.set_header_suffix(Some(&submit));
        let form = group.downgrade();
        submit.connect_clicked(move |_| {
            let Some(form) = form.upgrade() else { return };
            let mut next = Settings {
                provider: ids[provider.selected() as usize].into(),
                target: target.text().into(),
                endpoint: endpoint.text().into(),
                model: model.text().into(),
                key: key.text().into(),
                ..Settings::default()
            };
            if next.provider == "off" {
                next = Settings::default();
            }
            let (owner, label, buttons) = (owner.clone(), notice.clone(), buttons.clone());
            form.set_sensitive(false);
            glib::spawn_future_local(async move {
                let current = load(&owner).await;
                next.actions = current.actions;
                if next.provider != "off"
                    && next.provider == current.provider
                    && next.endpoint == current.endpoint
                    && next.model == current.model
                    && next.key == current.key
                {
                    next.rules = current.rules;
                }
                let empty = next.rules.is_empty();
                let saved = save(owner, next).await;
                if saved && empty {
                    buttons.set_visible(false);
                }
                label.set_text(t(if saved { "tr.saved" } else { "tr.failed" }));
                form.set_sensitive(true);
            });
        });
        group.add(&status);
    });
    page
}

fn remove_button(owner: &str, name: &str, room: Option<&str>) -> gtk::Button {
    let (owner, name, room) = (owner.to_owned(), name.to_owned(), room.map(str::to_owned));
    let label = match &room {
        Some(id) => format!("{} · {name} · {id}", t("tr.stopAction")),
        None => format!("{} · {name}", t("tr.remove")),
    };
    action(&label, move |b| {
        let (owner, name, room, b) = (owner.clone(), name.clone(), room.clone(), b.clone());
        glib::spawn_future_local(async move {
            let mut p = load(&owner).await;
            let deleting = room.is_none();
            if let Some(room) = room {
                if let Some(a) = p.actions.get_mut(&name) {
                    a.rules.remove(&room);
                }
            } else {
                p.actions.remove(&name);
            }
            if save(owner, p).await {
                if deleting && let Some(parent) = b.parent() {
                    parent.set_visible(false);
                } else {
                    b.set_visible(false);
                }
            } else {
                b.set_label(t("tr.actionFailed"));
            }
        });
    })
}

fn custom_list(list: &gtk::Box, owner: &str, p: &Settings) {
    while let Some(c) = list.first_child() {
        list.remove(&c);
    }
    for (name, a) in &p.actions {
        let row = gtk::Box::new(gtk::Orientation::Vertical, 3);
        row.append(&line(&format!("{name} · {}", a.endpoint)));
        for (room, filter) in &a.rules {
            let button = remove_button(owner, name, Some(room));
            if !filter.is_empty() {
                button.set_label(&format!("{} · {filter}", button.label().unwrap_or_default()));
            }
            row.append(&button);
        }
        let delete = remove_button(owner, name, None);
        row.append(&delete);
        list.append(&row);
    }
}

fn custom_settings(page: &adw::PreferencesPage, owner: &str) {
    let group = adw::PreferencesGroup::builder().title(t("tr.custom")).description(t("tr.actionConsent")).build();
    page.add(&group);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
    group.add(&list);
    let (id, rows) = (owner.to_owned(), list.clone());
    glib::spawn_future_local(async move {
        custom_list(&rows, &id, &load(&id).await);
    });
    let form = adw::ExpanderRow::builder().title(t("tr.add")).build();
    form.add_prefix(&gtk::Image::from_icon_name("list-add-symbolic"));
    group.add(&form);
    let entry = |title: &str| {
        let e = adw::EntryRow::builder().title(t(title)).build();
        form.add_row(&e);
        e
    };
    let name = entry("tr.actionName");
    let prompt = adw::SwitchRow::builder().title(t("tr.prompt")).build();
    form.add_row(&prompt);
    let endpoint = entry("tr.address");
    let model = entry("tr.model");
    let instruction = entry("tr.instruction");
    let key = adw::PasswordEntryRow::builder().title(t("tr.key")).build();
    form.add_row(&key);
    let hint = gtk::Label::builder()
        .label(t("tr.httpHint"))
        .css_classes(["caption", "dim-label"])
        .wrap(true)
        .xalign(0.)
        .margin_start(12)
        .margin_end(12)
        .margin_top(8)
        .margin_bottom(8)
        .build();
    form.add_row(&hint);
    let secret = key.clone();
    endpoint.connect_changed(move |_| secret.set_text(""));
    model.set_visible(false);
    let (ai, url) = (model.clone(), endpoint.clone());
    prompt.connect_active_notify(move |s| {
        ai.set_visible(s.is_active());
        hint.set_visible(!s.is_active());
        url.set_title(t(if s.is_active() { "tr.url" } else { "tr.address" }));
        url.set_text("");
    });
    let status = feedback();
    let (owner, label) = (owner.to_owned(), status.clone());
    let add = gtk::Button::builder()
        .label(t("tr.add"))
        .css_classes(["suggested-action"])
        .halign(gtk::Align::End)
        .margin_top(8)
        .margin_bottom(8)
        .margin_end(12)
        .build();
    form.add_row(&add);
    let weak = form.downgrade();
    add.connect_clicked(move |b| {
        let form = weak.clone();
        let a = CustomAction {
            prompt: prompt.is_active(),
            endpoint: endpoint.text().trim().to_owned(),
            key: key.text().into(),
            model: model.text().into(),
            instruction: instruction.text().into(),
            rules: Default::default(),
        };
        let (owner, label, list, b) = (owner.clone(), label.clone(), list.clone(), b.clone());
        let fields = [name.clone(), endpoint.clone(), model.clone(), instruction.clone()];
        let title = name.text().trim().to_owned();
        b.set_sensitive(false);
        glib::spawn_future_local(async move {
            let mut p = load(&owner).await;
            if !a.valid() || title.is_empty() || p.actions.contains_key(&title) {
                label.set_text(t("tr.actionError"));
            } else {
                p.actions.insert(title, a);
                if save(owner.clone(), p.clone()).await {
                    custom_list(&list, &owner, &p);
                    if let Some(form) = form.upgrade() {
                        form.set_expanded(false);
                    }
                    for field in fields {
                        field.set_text("");
                    }
                    label.set_text(t("tr.saved"));
                } else {
                    label.set_text(t("tr.actionFailed"));
                }
            }
            b.set_sensitive(true);
        });
    });
    group.add(&status);
}
