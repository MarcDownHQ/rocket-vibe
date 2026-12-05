//! "Export chat": a choice of media, a save dialog, the progress, then the
//! end: complete, or incomplete with its reason and the partial file kept
//! under a partial name or deleted.
//! Escape and a click outside the progress ask before stopping, as its
//! Cancel does: stopping drops what was read so far.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use rv_core::export::{self, Done, Job, PrivateRoom};
use rv_core::provider::Chat;

use crate::i18n::t;
use crate::{on_tokio, widgets};

/// Asks with or without media, then where, then exports `rid`.
pub fn start(parent: &impl IsA<gtk::Widget>, chat: Chat, rid: &str, title: &str, private: Option<PrivateRoom>) {
    let dialog = adw::AlertDialog::builder()
        .heading(t("export.title"))
        .body(t("export.choose"))
        .default_response("text")
        .close_response("cancel")
        .prefer_wide_layout(true)
        .build();
    dialog.add_responses(&[
        ("cancel", t("export.cancel")),
        ("text", t("export.without_media")),
        ("media", t("export.with_media")),
    ]);
    dialog.set_response_appearance("media", adw::ResponseAppearance::Suggested);
    let (parent_widget, rid, title) = (parent.as_ref().clone(), rid.to_owned(), title.to_owned());
    dialog.connect_response(None, move |_, response| {
        let media = match response {
            "text" => false,
            "media" => true,
            _ => return,
        };
        choose_file(&parent_widget, chat.clone(), &rid, &title, media, private.clone());
    });
    widgets::present(&dialog, Some(parent));
}

fn choose_file(parent: &gtk::Widget, chat: Chat, rid: &str, title: &str, media: bool, private: Option<PrivateRoom>) {
    let window = parent.root().and_downcast::<gtk::Window>();
    let (parent, rid) = (parent.clone(), rid.to_owned());
    gtk::FileDialog::builder()
        .title(t("export.title"))
        .initial_name(export::file_name(title, media))
        .modal(true)
        .build()
        .save(window.as_ref(), None::<&gio::Cancellable>, move |chosen| {
            if let Some(dest) = chosen.ok().and_then(|f| f.path()) {
                run(&parent, chat, export::Request { rid, dest, media }, private);
            }
        });
}

struct Progress {
    dialog: adw::Dialog,
    count: gtk::Label,
    oldest: gtk::Label,
    content: gtk::Box,
}

fn label(classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).css_classes(classes).build()
}

fn progress_dialog() -> Progress {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    content.append(&gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).build());
    let running = label(&["title-4"]);
    running.set_label(t("export.running"));
    content.append(&running);
    let count = label(&[]);
    let oldest = label(&["dim-label"]);
    content.append(&count);
    content.append(&oldest);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&content));
    let dialog = adw::Dialog::builder()
        .title(t("export.title"))
        .content_width(400)
        .child(&view)
        .can_close(false)
        .css_classes(["room-export"])
        .build();
    Progress { dialog, count, oldest, content }
}

impl Progress {
    fn show(&self, p: export::Progress) {
        self.count.set_label(&rv_core::i18n::tn("export.count", p.messages as i64));
        let date = (p.oldest_ts > 0)
            .then(|| rv_core::timeline::local(p.oldest_ts).format("%d/%m/%Y").to_string())
            .map(|date| rv_core::i18n::tf("export.oldest", &[("date", &date)]));
        self.oldest.set_label(date.as_deref().unwrap_or_default());
        self.oldest.set_visible(date.is_some());
    }

    fn clear(&self) {
        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }
    }
}

/// Asks before stopping; a click outside keeps it running, as "Keep exporting" does.
fn confirm_stop(dialog: &adw::Dialog, job: Arc<Job>) {
    let alert = adw::AlertDialog::builder()
        .heading(t("export.stop_heading"))
        .body(t("export.stop_body"))
        .default_response("continue")
        .close_response("continue")
        .build();
    alert.add_responses(&[("continue", t("export.continue")), ("stop", t("export.stop"))]);
    alert.set_response_appearance("stop", adw::ResponseAppearance::Destructive);
    alert.connect_response(Some("stop"), move |_, _| job.cancel());
    widgets::present(&alert, Some(dialog));
}

fn run(parent: &gtk::Widget, chat: Chat, request: export::Request, private: Option<PrivateRoom>) {
    let phone = matches!(chat, Chat::WhatsApp(_));
    let progress = Rc::new(progress_dialog());
    progress.show(export::Progress::default());
    widgets::present(&progress.dialog, Some(parent));
    let cancel = gtk::Button::builder()
        .label(t("export.cancel"))
        .halign(gtk::Align::Center)
        .css_classes(["pill"])
        .margin_top(8)
        .build();
    progress.content.append(&cancel);
    glib::spawn_future_local(async move {
        let job = on_tokio(async move { export::start(chat, request, private) }).await;
        let stopping = job.clone();
        progress.dialog.connect_close_attempt(move |dialog| confirm_stop(dialog, stopping.clone()));
        let (dialog, stopping) = (progress.dialog.downgrade(), job.clone());
        cancel.connect_clicked(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                confirm_stop(&dialog, stopping.clone());
            }
        });
        let done = loop {
            if let Some(done) = job.done() {
                break done;
            }
            progress.show(job.progress());
            let waiting = job.clone();
            on_tokio(async move {
                let _ = tokio::time::timeout(Duration::from_secs(1), waiting.changed()).await;
            })
            .await;
        };
        finish(&progress, done, phone);
    });
}

fn button(text: &str, classes: &[&str]) -> gtk::Button {
    gtk::Button::builder().label(text).halign(gtk::Align::Center).css_classes(classes).build()
}

fn closes(dialog: &adw::Dialog) -> impl Fn(&gtk::Button) + 'static {
    let dialog = dialog.downgrade();
    move |_| {
        if let Some(dialog) = dialog.upgrade() {
            dialog.force_close();
        }
    }
}

fn file_label(path: &std::path::Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn finish(progress: &Rc<Progress>, done: Done, phone: bool) {
    let dialog = progress.dialog.clone();
    if done.reason.as_deref() == Some(export::CANCELLED) {
        dialog.force_close();
        return;
    }
    progress.clear();
    let count = rv_core::i18n::tn("export.count", done.messages as i64);
    let path = PathBuf::from(&done.path);
    let missing =
        (done.missing_media > 0).then(|| rv_core::i18n::tn("export.missing_media", done.missing_media as i64));
    let status = adw::StatusPage::builder().vexpand(true).css_classes(["compact"]).build();
    let buttons =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).halign(gtk::Align::Center).build();
    status.set_child(Some(&buttons));
    progress.content.append(&status);
    if done.complete {
        status.set_icon_name(Some("emblem-ok-symbolic"));
        status.set_title(t("export.done"));
        let body = rv_core::i18n::tf("export.done_body", &[("count", &count), ("file", &file_label(&path))]);
        status.set_description(Some(&[Some(body), missing].into_iter().flatten().collect::<Vec<_>>().join("\n")));
        let close = button(t("export.close"), &["pill", "suggested-action"]);
        close.connect_clicked(closes(&dialog));
        buttons.append(&close);
        allow_close(&dialog, None);
        return;
    }
    let reason = rv_core::i18n::export_reason(done.reason.as_deref().unwrap_or_default(), phone);
    if done.path.is_empty() {
        status.set_icon_name(Some("dialog-error-symbolic"));
        status.set_title(t("export.failed"));
        status.set_description(Some(&reason));
        let close = button(t("export.close"), &["pill"]);
        close.connect_clicked(closes(&dialog));
        buttons.append(&close);
        allow_close(&dialog, None);
        return;
    }
    status.set_icon_name(Some("dialog-warning-symbolic"));
    status.set_title(t("export.incomplete"));
    let body = rv_core::i18n::tf("export.incomplete_body", &[("reason", &reason), ("count", &count)]);
    status.set_description(Some(&[Some(body), missing].into_iter().flatten().collect::<Vec<_>>().join("\n")));
    let keep = button(t("export.keep_partial"), &["pill", "suggested-action"]);
    let delete = button(t("export.delete"), &["pill", "destructive-action"]);
    buttons.append(&keep);
    buttons.append(&delete);
    let kept = Rc::new(std::cell::Cell::new(false));
    let keep_file: Rc<dyn Fn()> = {
        let (path, kept, status) = (path.clone(), kept.clone(), status.clone());
        Rc::new(move || {
            if kept.replace(true) {
                return;
            }
            if let Ok(renamed) = export::keep_partial(&path) {
                status.set_description(Some(&rv_core::i18n::tf("export.kept", &[("file", &file_label(&renamed))])));
            }
        })
    };
    let (k, close) = (keep_file.clone(), closes(&dialog));
    keep.connect_clicked(move |b| {
        k();
        close(b);
    });
    let (close, kept_flag) = (closes(&dialog), kept.clone());
    delete.connect_clicked(move |b| {
        if !kept_flag.replace(true) {
            let _ = std::fs::remove_file(&path);
        }
        close(b);
    });
    allow_close(&dialog, Some(keep_file));
}

/// The end can be closed like any dialog; an incomplete file still on
/// screen is kept under its partial name, never under the complete one.
fn allow_close(dialog: &adw::Dialog, keep: Option<Rc<dyn Fn()>>) {
    dialog.set_can_close(true);
    if let Some(keep) = keep {
        dialog.connect_closed(move |_| keep());
    }
}
