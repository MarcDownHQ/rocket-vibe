use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;
use rv_core::teams_call::{TransferTarget, WindowCall};
use rv_core::voice::VoiceController;

use crate::i18n::t;
use crate::on_tokio;

pub(super) fn picker(call: WindowCall, voice: VoiceController, peer: String) -> gtk::Box {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let entry = gtk::Entry::builder().placeholder_text(t("call.transfer_search")).build();
    let rows = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let scroll =
        gtk::ScrolledWindow::builder().child(&rows).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    column.append(&entry);
    column.append(&scroll);
    let generation = Rc::new(Cell::new(0_u64));
    let rows = rows.downgrade();
    entry.connect_changed(move |entry| {
        let Some(rows) = rows.upgrade() else { return };
        let next = generation.get() + 1;
        generation.set(next);
        clear(&rows);
        let query = entry.text().trim().to_owned();
        if query.is_empty() {
            return;
        }
        rows.append(&gtk::Label::new(Some(t("social.searching"))));
        let (entry, rows) = (entry.downgrade(), rows.downgrade());
        let (generation, call, voice, peer) = (generation.clone(), call.clone(), voice.clone(), peer.clone());
        glib::spawn_future_local(async move {
            glib::timeout_future(Duration::from_millis(300)).await;
            let snapshot = voice.snapshot();
            if generation.get() != next || snapshot.transfer_peer() != Some(&peer) || entry.upgrade().is_none() {
                return;
            }
            let results = on_tokio(async move { call.transfer_targets(&snapshot, &query).await }).await;
            let (Some(rows), Some(entry)) = (rows.upgrade(), entry.upgrade()) else { return };
            if generation.get() != next {
                return;
            }
            clear(&rows);
            match results {
                Err(_) => rows.append(&gtk::Label::new(Some(t("spotlight.failed")))),
                Ok(items) if items.is_empty() => rows.append(&gtk::Label::new(Some(t("spotlight.none")))),
                Ok(items) => {
                    for target in items {
                        let button = gtk::Button::with_label(&target.label);
                        let (rows_ref, entry_ref) = (rows.downgrade(), entry.downgrade());
                        let (voice, peer) = (voice.clone(), peer.clone());
                        button.connect_clicked(move |_| {
                            if let (Some(rows), Some(entry)) = (rows_ref.upgrade(), entry_ref.upgrade()) {
                                confirm(&rows, &entry, &voice, &peer, &target);
                            }
                        });
                        rows.append(&button);
                    }
                }
            }
        });
    });
    column
}

fn clear(rows: &gtk::Box) {
    while let Some(row) = rows.first_child() {
        rows.remove(&row);
    }
}

fn confirm(rows: &gtk::Box, entry: &gtk::Entry, voice: &VoiceController, peer: &str, target: &TransferTarget) {
    entry.set_visible(false);
    clear(rows);
    rows.append(
        &gtk::Label::builder().label(&target.confirmation).wrap(true).justify(gtk::Justification::Center).build(),
    );
    let change = gtk::Button::with_label(t("call.transfer_change"));
    let entry = entry.downgrade();
    change.connect_clicked(move |_| {
        if let Some(entry) = entry.upgrade() {
            entry.set_visible(true);
            entry.emit_by_name::<()>("changed", &[]);
            entry.grab_focus();
        }
    });
    rows.append(&change);
    let send = gtk::Button::builder().label(t("call.transfer")).css_classes(["suggested-action"]).build();
    let (voice, peer, target) = (voice.clone(), peer.to_owned(), target.clone());
    send.connect_clicked(move |button| {
        button.set_sensitive(false);
        voice.confirm_transfer(&peer, target.id.clone(), target.name.clone());
    });
    rows.append(&send);
}
