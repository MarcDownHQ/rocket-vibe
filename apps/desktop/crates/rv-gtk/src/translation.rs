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
    translation::{Settings, Translation, account},
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Clone, PartialEq, Eq, Hash)]
struct Message {
    owner: String,
    room: String,
    id: String,
    text: String,
}
impl Message {
    fn new(info: &SessionInfo, row: &MessageRow) -> Option<Self> {
        if row.outbox_status.is_some() || row.system_type.is_some() || row.encrypted_raw.is_some() || row.form.is_some()
        {
            return None;
        }
        Some(Self {
            owner: account(info),
            room: row.rid.clone(),
            id: row.id.clone(),
            text: rv_core::actions::copyable_text(row.text.as_deref())?.to_owned(),
        })
    }
}

#[derive(Clone)]
enum Output {
    Loading,
    Hidden,
    Failed,
    Ready(Translation),
}
#[derive(Default)]
struct State {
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
        s.rows.retain(|(m, _)| m.owner != owner);
        s.cache.retain(|m, _| m.owner != owner);
    });
}
fn available(p: Settings) -> Settings {
    if p.provider == "experimental" && !crate::experimental_preview::enabled() { Settings::default() } else { p }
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
        old.rules.clone_from(&p.rules);
        s.cache.retain(|m, v| m.owner != owner || old == p && matches!(v, Output::Ready(_)));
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
    let rows = STATE.with_borrow_mut(|s| {
        if s.cache.len() >= 256
            && !s.cache.contains_key(m)
            && let Some(key) = s.cache.keys().next().cloned()
        {
            s.cache.remove(&key);
        }
        s.cache.insert(m.clone(), value);
        s.rows.iter().filter(|(k, _)| k == m).filter_map(|(_, w)| w.upgrade()).collect::<Vec<_>>()
    });
    for widget in rows {
        draw(m, &widget);
    }
}
pub fn visible(scroll: &gtk::ScrolledWindow) {
    let rows = STATE.with_borrow(|s| {
        s.rows
            .iter()
            .filter(|(m, _)| {
                s.configs.get(&m.owner).is_some_and(|p| p.rules.contains_key(&m.room)) && !s.cache.contains_key(m)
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
    let active = STATE.with_borrow(|s| {
        s.configs.get(&m.owner).is_some_and(|p| p.provider != "experimental" && p.rules.contains_key(&m.room))
            && !s.cache.contains_key(m)
    });
    if !active || !slot.is_mapped() {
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
        run(m.clone(), None, true);
    }
}
fn run(m: Message, target: Option<String>, auto: bool) {
    update(&m, Output::Loading);
    glib::spawn_future_local(async move {
        let p = load(&m.owner).await;
        if auto && !p.rules.contains_key(&m.room) {
            return;
        }
        let mut request = p.clone();
        if let Some(target) = target {
            request.target = target;
        }
        let words = m.text.clone();
        let allow = !auto && request.provider == "experimental" && crate::experimental_preview::enabled();
        let result = on_tokio(async move { request.translate(&words, allow).await }).await;
        if !STATE
            .with_borrow(|s| s.configs.get(&m.owner) == Some(&p) && matches!(s.cache.get(&m), Some(Output::Loading)))
        {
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
    let (result, p) =
        STATE.with_borrow(|s| (s.cache.get(m).cloned(), s.configs.get(&m.owner).cloned().unwrap_or_default()));
    let Some(v) = result else { return };
    let bar = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(6).build();
    match v {
        Output::Hidden => return,
        Output::Loading => slot.append(&line(t("tr.loading"))),
        Output::Failed => {
            slot.append(&line(if p.provider == "off" { t("tr.setup") } else { t("tr.failed") }));
            let msg = m.clone();
            bar.insert(&action(t("tr.retry"), move |_| run(msg.clone(), None, false)), -1);
        }
        Output::Ready(v) => {
            let provider = match p.provider.as_str() {
                "experimental" => "Google Translate (experimental)",
                "google" => "Google Cloud Translation",
                "libre" => "LibreTranslate",
                _ => "OpenAI compatible",
            };
            slot.append(&line(&format!("{} → {} · {provider}", v.source, v.target)));
            slot.append(&line(&v.text));
            bar.insert(&action(t("actions.copy"), move |b| b.clipboard().set_text(&v.text)), -1);
            let code = gtk::Entry::builder()
                .text(&v.target)
                .width_chars(5)
                .max_width_chars(8)
                .max_length(12)
                .tooltip_text(t("tr.target"))
                .build();
            bar.insert(&code, -1);
            let msg = m.clone();
            bar.insert(&action(t("tr.translate"), move |_| run(msg.clone(), Some(code.text().to_string()), false)), -1);
            let active = p.rules.contains_key(&m.room);
            if p.provider != "experimental"
                && (active || v.target == p.target && v.source != v.target && rv_core::translation::language(&v.source))
            {
                let msg = m.clone();
                bar.insert(
                    &action(t(if active { "tr.stop" } else { "tr.always" }), move |button| {
                        let mut next = p.clone();
                        if active {
                            next.rules.remove(&msg.room);
                        } else {
                            next.rules.insert(msg.room.clone(), v.source.clone());
                        }
                        let dialog = adw::AlertDialog::builder()
                            .heading(t(if active { "tr.stop" } else { "tr.always" }))
                            .body(if active { "" } else { t("tr.notice") })
                            .build();
                        dialog.add_response("cancel", t("tr.cancel"));
                        dialog.set_close_response("cancel");
                        dialog.add_response("save", t("tr.save"));
                        let owner = msg.owner.clone();
                        dialog.connect_response(Some("save"), move |_, _| {
                            let (id, next) = (owner.clone(), next.clone());
                            glib::spawn_future_local(async move {
                                save(id, next).await;
                            });
                        });
                        crate::widgets::present(&dialog, Some(button));
                    }),
                    -1,
                );
            }
        }
    }
    let msg = m.clone();
    bar.insert(&action(t("tr.hide"), move |_| update(&msg, Output::Hidden)), -1);
    slot.append(&bar);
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
    let pop = popover.clone();
    column.append(&action(t("tr.translate"), move |_| {
        pop.popdown();
        run(m.clone(), None, false);
    }));
}

pub fn room_controls(column: &gtk::Box, info: &SessionInfo, room: &str) {
    let (owner, room) = (account(info), room.to_owned());
    let parent = column.downgrade();
    glib::spawn_future_local(async move {
        let p = load(&owner).await;
        let Some(source) = p.rules.get(&room) else {
            return;
        };
        let Some(parent) = parent.upgrade() else {
            return;
        };
        parent.append(&action(&format!("{} · {source}", t("tr.stop")), move |b| {
            let (id, r, b) = (owner.clone(), room.clone(), b.clone());
            glib::spawn_future_local(async move {
                let mut next = load(&id).await;
                next.rules.remove(&r);
                if save(id, next).await {
                    b.set_visible(false);
                }
            });
        }));
    });
}

pub fn settings(info: &SessionInfo) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder().title(t("tr.name")).description(t("tr.consent")).build();
    page.add(&group);
    let owner = account(info);
    glib::spawn_future_local(async move {
        let p = load(&owner).await;
        let ids = ["off", "libre", "google", "openai", "experimental"];
        let names =
            gtk::StringList::new(&[t("tr.off"), "LibreTranslate", "Google Cloud Translation", "OpenAI compatible"]);
        if crate::experimental_preview::enabled() {
            names.append("Google Translate (experimental)");
        }
        let provider = adw::ComboRow::builder()
            .title(t("tr.name"))
            .model(&names)
            .selected(ids.iter().position(|v| *v == p.provider).unwrap_or(0) as u32)
            .build();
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
        let (url, secret, ai) = (endpoint.clone(), key.clone(), model.clone());
        let warning = line(t("tr.experimental"));
        group.add(&warning);
        let adapt = move |row: &adw::ComboRow| {
            let v = row.selected();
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
        let status = line("");
        let rules = Rc::new(RefCell::new(p.rules));
        let buttons = gtk::Box::new(gtk::Orientation::Vertical, 3);
        for (room, source) in rules.borrow().iter() {
            let (r, room) = (rules.clone(), room.clone());
            buttons.append(&action(&format!("{} · {source} · {room}", t("tr.stop")), move |b| {
                r.borrow_mut().remove(&room);
                b.set_visible(false);
            }));
        }
        group.add(&buttons);
        let notice = status.clone();
        group.add(&action(t("tr.save"), move |b| {
            let mut next = Settings {
                provider: ids[provider.selected() as usize].into(),
                target: target.text().into(),
                endpoint: endpoint.text().into(),
                model: model.text().into(),
                key: key.text().into(),
                rules: rules.borrow().clone(),
            };
            if next.provider == "off" {
                next = Settings::default();
            }
            if next.provider != p.provider || next.endpoint != p.endpoint || next.model != p.model || next.key != p.key
            {
                next.rules.clear();
            }
            let (buttons, rules) = (buttons.clone(), rules.clone());
            let (owner, label, b) = (owner.clone(), notice.clone(), b.clone());
            b.set_sensitive(false);
            glib::spawn_future_local(async move {
                let empty = next.rules.is_empty();
                let saved = save(owner, next).await;
                if saved && empty {
                    rules.borrow_mut().clear();
                    buttons.set_visible(false);
                }
                label.set_text(t(if saved { "tr.saved" } else { "tr.failed" }));
                b.set_sensitive(true);
            });
        }));
        group.add(&status);
    });
    page
}
