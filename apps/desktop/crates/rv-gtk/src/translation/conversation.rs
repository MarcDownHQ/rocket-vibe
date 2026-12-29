use super::{Output, STATE, Settings, account, automatic, draw, feedback, load, provider_name, remove_button, save, t};
use adw::prelude::*;
use gtk::glib;
use rv_core::{provider::Chat, translation::language};

pub(super) fn hidden(owner: &str, room: &str) -> bool {
    STATE.with_borrow(|s| s.hidden.contains(&(owner.to_owned(), room.to_owned())))
}

pub(super) fn set_hidden(owner: &str, room: &str, hide: bool) {
    let rows = STATE.with_borrow_mut(|s| {
        let key = (owner.to_owned(), room.to_owned());
        if hide {
            s.hidden.insert(key);
        } else {
            s.hidden.remove(&key);
        }
        s.rows.iter().filter(|(m, _)| m.owner == owner && m.room == room).cloned().collect::<Vec<_>>()
    });
    for (m, weak) in rows {
        if let Some(slot) = weak.upgrade() {
            draw(&m, &slot);
            if !hide {
                automatic(&m, &slot, None);
            }
        }
    }
}

pub fn room_controls(column: &gtk::Box, chat: &Chat, room: &str) {
    let allowed = match chat {
        Chat::Legacy(s) => !s.store.room_encrypted(room),
        Chat::Native(s) => matches!(s.store.room_encrypted(room), Ok(false)),
        Chat::WhatsApp(_) => true,
    };
    if !allowed {
        return;
    }
    let container = gtk::Box::new(gtk::Orientation::Vertical, 6);
    column.append(&container);
    let (owner, room) = (account(chat.info()), room.to_owned());
    let parent = container.downgrade();
    glib::spawn_future_local(async move {
        let p = load(&owner).await;
        let Some(parent) = parent.upgrade() else { return };
        render(&parent, &owner, &room, p);
    });
}

fn render(parent: &gtk::Box, owner: &str, room: &str, settings: Settings) {
    while let Some(c) = parent.first_child() {
        parent.remove(&c);
    }
    for (name, a) in &settings.actions {
        if a.rules.contains_key(room) {
            parent.append(&remove_button(owner, name, Some(room)));
        }
    }
    if settings.provider == "off" {
        return;
    }
    let group = adw::PreferencesGroup::new();
    parent.append(&group);
    let show = adw::SwitchRow::builder().title(t("tr.showAll")).active(!hidden(owner, room)).build();
    let (id, rid) = (owner.to_owned(), room.to_owned());
    show.connect_active_notify(move |s| {
        set_hidden(&id, &rid, !s.is_active());
        s.set_subtitle(if s.is_active() { "" } else { t("tr.paused") });
    });
    if !show.is_active() {
        show.set_subtitle(t("tr.paused"));
    }
    group.add(&show);
    let source = settings.rules.get(room);
    let subtitle = source.map_or_else(
        || t("tr.off").to_owned(),
        |lang| format!("{lang} → {} · {}", settings.target, provider_name(&settings)),
    );
    let row = adw::ActionRow::builder().title(t("tr.auto")).subtitle(subtitle).build();
    let button = gtk::Button::builder()
        .label(t(if source.is_some() { "tr.end" } else { "tr.start" }))
        .valign(gtk::Align::Center)
        .build();
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    group.add(&row);
    let error = feedback();
    parent.append(&error);
    let (owner, room, panel) = (owner.to_owned(), room.to_owned(), parent.downgrade());
    let stop = source.is_some();
    let (id, rid, expected) = (owner.clone(), room.clone(), settings.clone());
    let change = move |source: Option<String>| {
        let Some(parent) = panel.upgrade() else { return };
        parent.set_sensitive(false);
        let (owner, room, p, error) = (id.clone(), rid.clone(), expected.clone(), error.clone());
        glib::spawn_future_local(async move {
            let mut next = load(&owner).await;
            if p == next {
                if let Some(source) = source {
                    next.rules.insert(room.clone(), source);
                } else {
                    next.rules.remove(&room);
                }
                if save(owner.clone(), next.clone()).await {
                    render(&parent, &owner, &room, next);
                } else {
                    error.set_text(t("tr.failed"));
                }
            } else {
                render(&parent, &owner, &room, next);
            }
            parent.set_sensitive(true);
        });
    };
    if stop {
        button.connect_clicked(move |_| change(None));
    } else {
        button.connect_clicked(move |button| setup(button, &owner, &room, &settings, change.clone()));
    }
}

fn setup(
    button: &gtk::Button,
    owner: &str,
    room: &str,
    settings: &Settings,
    change: impl Fn(Option<String>) + 'static,
) {
    let dialog = adw::AlertDialog::builder()
        .heading(t("tr.auto"))
        .body(format!("{} · {}", provider_name(settings), t("tr.notice")))
        .build();
    let group = adw::PreferencesGroup::new();
    let code = adw::EntryRow::builder().title(t("tr.source")).build();
    group.add(&code);
    group.add(&adw::ActionRow::builder().title(t("tr.into")).subtitle(&settings.target).build());
    dialog.set_extra_child(Some(&group));
    dialog.add_response("cancel", t("tr.cancel"));
    dialog.set_close_response("cancel");
    dialog.add_response("enable", t("tr.enable"));
    dialog.set_response_appearance("enable", adw::ResponseAppearance::Suggested);
    dialog.set_response_enabled("enable", false);
    let (weak, target) = (dialog.downgrade(), settings.target.clone());
    code.connect_changed(move |row| {
        let source = row.text().trim().to_lowercase();
        if let Some(dialog) = weak.upgrade() {
            dialog.set_response_enabled("enable", language(&source) && !source.eq_ignore_ascii_case(&target));
        }
    });
    let suggested = STATE.with_borrow(|s| {
        s.rows.iter().rev().filter(|(m, w)| m.owner == owner && m.room == room && w.upgrade().is_some()).find_map(
            |(m, _)| match s.cache.get(m)? {
                Output::Ready(v) if language(&v.source) && v.source != settings.target => Some(v.source.clone()),
                _ => None,
            },
        )
    });
    if let Some(lang) = suggested {
        code.set_text(&lang);
    }
    dialog.connect_response(Some("enable"), move |_, _| change(Some(code.text().trim().to_lowercase())));
    crate::widgets::present(&dialog, Some(button));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translation::{Message, update, visible};
    use rv_core::translation::Translation;

    #[test]
    #[ignore = "requires a GTK display"]
    fn visibility_preserves_results_and_limits_automatic_work_to_the_viewport() {
        adw::init().unwrap();
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let scroll = gtk::ScrolledWindow::builder().child(&column).build();
        let window = adw::Window::builder().content(&scroll).default_width(420).default_height(260).build();
        let message = |id: &str| Message {
            owner: "account".into(),
            room: "room".into(),
            id: id.into(),
            text: "Bonjour".into(),
            action: String::new(),
        };
        let add = |msg: &Message| {
            let row = gtk::Box::builder().height_request(64).build();
            let slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
            row.append(&slot);
            column.append(&row);
            STATE.with_borrow_mut(|s| s.rows.push((msg.clone(), slot.downgrade())));
            slot
        };
        let first = message("1");
        let second = message("2");
        let last = message("3");
        let top = add(&first);
        let mid = add(&second);
        column.append(&gtk::Box::builder().height_request(2000).build());
        let bottom = add(&last);
        let mut settings = Settings { provider: "libre".into(), ..Settings::default() };
        settings.rules.insert(first.room.clone(), "fr".into());
        STATE.with_borrow_mut(|s| s.configs.insert(first.owner.clone(), settings));
        update(&first, Output::Ready(Translation { text: "Hello".into(), source: "fr".into(), target: "en".into() }));
        window.present();
        let settle =
            || glib::MainContext::default().block_on(glib::timeout_future(std::time::Duration::from_millis(250)));
        settle();
        let menu = top.first_child().unwrap().last_child().and_downcast::<gtk::MenuButton>().unwrap();
        let model = menu.menu_model().unwrap();
        assert_eq!(model.n_items(), 3);
        for (i, key) in ["tr.copyTranslation", "tr.to", "tr.hideTranslation"].iter().enumerate() {
            assert_eq!(model.item_attribute_value(i as i32, "label", None).unwrap().str(), Some(t(key)));
        }
        set_hidden("account", "room", true);
        assert!(hidden("account", "room"));
        assert!(!hidden("other", "room") && !hidden("account", "other"));
        visible(&scroll);
        assert!(top.first_child().is_none() && mid.first_child().is_none());
        assert_eq!(STATE.with_borrow(|s| s.cache.len()), 1);
        set_hidden("account", "room", false);
        assert!(top.first_child().is_some());
        assert!(mid.first_child().unwrap().first_child().and_downcast::<gtk::Spinner>().unwrap().is_spinning());
        assert!(bottom.first_child().is_none());
        set_hidden("account", "room", true);
        scroll.vadjustment().set_value(scroll.vadjustment().upper());
        settle();
        visible(&scroll);
        assert_eq!(STATE.with_borrow(|s| s.cache.len()), 1);
        set_hidden("account", "room", false);
        assert!(mid.first_child().is_none());
        assert!(bottom.first_child().is_some());
        window.close();
    }
}
