//! Adding a WhatsApp account: a dialog showing the QR the phone scans, on a
//! new sealed state (`rv_desktop::whatsapp_link`).
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use gtk::glib;
use rv_core::session::SessionInfo;
use rv_core::whatsapp::{self, Connector};
pub use rv_desktop::whatsapp_link::adopt_pilot;
use rv_desktop::whatsapp_link::{
    abandon, can_retry, linked as keep, number_refused, pairing_code, start, status as words,
};

use crate::i18n::t;
use crate::on_tokio;

/// Opens the linking dialog; `done` gets the account once the phone linked it
/// and it is saved. Closing the dialog (Cancel, Escape, a click outside)
/// stops the attempt and erases its state.
pub fn open(parent: &impl IsA<gtk::Widget>, done: impl Fn(SessionInfo) + 'static) {
    let dialog = adw::Dialog::builder().title(t("wa.link_title")).content_width(420).build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(16)
        .margin_top(12)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    content.append(
        &gtk::Label::builder()
            .label(t("wa.link_help"))
            .wrap(true)
            .justify(gtk::Justification::Center)
            .max_width_chars(48)
            .build(),
    );
    let qr = gtk::DrawingArea::builder().content_width(260).content_height(260).halign(gtk::Align::Center).build();
    qr.update_property(&[gtk::accessible::Property::Label(t("wa.qr"))]);
    qr.add_css_class("whatsapp-qr");
    content.append(&qr);
    let status = gtk::Label::builder().label(t("wa.connecting")).css_classes(["dim-label"]).wrap(true).build();
    content.append(&status);
    let refresh = gtk::Button::builder()
        .label(t("wa.reconnect"))
        .halign(gtk::Align::Center)
        .css_classes(["pill"])
        .visible(false)
        .build();
    content.append(&refresh);
    // Without a camera to scan with (or from the phone itself): a code instead.
    let by_number = gtk::Expander::builder().label(t("wa.pair_number")).build();
    let number_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(8).build();
    number_box.append(
        &gtk::Label::builder()
            .label(t("wa.pair_number_help"))
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label", "caption"])
            .build(),
    );
    let number =
        gtk::Entry::builder().input_purpose(gtk::InputPurpose::Phone).placeholder_text("+33 6 12 34 56 78").build();
    let ask =
        gtk::Button::builder().label(t("wa.pair_number_ask")).css_classes(["pill"]).halign(gtk::Align::Center).build();
    let code =
        gtk::Label::builder().selectable(true).css_classes(["title-1", "whatsapp-pairing-code"]).visible(false).build();
    let code_help = gtk::Label::builder()
        .label(t("wa.pair_code_help"))
        .wrap(true)
        .justify(gtk::Justification::Center)
        .visible(false)
        .build();
    number_box.append(&number);
    number_box.append(&ask);
    number_box.append(&code);
    number_box.append(&code_help);
    by_number.set_child(Some(&number_box));
    content.append(&by_number);
    content.append(
        &gtk::Label::builder()
            .label(t("wa.local"))
            .wrap(true)
            .max_width_chars(48)
            .css_classes(["dim-label", "caption"])
            .build(),
    );
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    let state = match whatsapp::new_state_id() {
        Ok(state) => state,
        Err(_) => return,
    };
    let connector: Rc<RefCell<Option<Arc<Connector>>>> = Rc::default();
    let linked = Rc::new(Cell::new(false));
    let closed = Rc::new(Cell::new(false));
    let done = Rc::new(done);

    let (c, entry) = (connector.clone(), number.clone());
    ask.connect_clicked(move |button| {
        let digits: String = entry.text().chars().filter(char::is_ascii_digit).collect();
        if let Some(connector) = c.borrow().as_ref()
            && !digits.is_empty()
            && connector.pair_phone(digits).is_ok()
        {
            button.set_sensitive(false);
        }
    });
    let c = connector.clone();
    refresh.connect_clicked(move |button| {
        button.set_visible(false);
        if let Some(connector) = c.borrow().as_ref() {
            let _ = connector.reconnect();
        }
    });
    let (c, l, cl, s) = (connector.clone(), linked.clone(), closed.clone(), state.clone());
    dialog.connect_closed(move |_| {
        cl.set(true);
        if l.get() {
            return;
        }
        // Abandoned: the helper stops and the half-made state goes.
        let connector = c.borrow_mut().take();
        let state = s.clone();
        rv_desktop::runtime().spawn(async move { abandon(connector, &state).await });
    });
    crate::widgets::present(&dialog, Some(parent));

    let dialog_weak = dialog.downgrade();
    glib::spawn_future_local(async move {
        let asked = state.clone();
        let started = on_tokio(async move { start(&asked).await }).await;
        let started = match started {
            Ok(started) => started,
            Err(_) => {
                status.set_label(t("wa.start_failed"));
                return;
            }
        };
        if closed.get() {
            started.stop();
            return;
        }
        connector.replace(Some(started.clone()));
        let mut changes = started.subscribe();
        let mut shown: Option<String> = None;
        loop {
            let s = started.snapshot();
            if let Some((code, _)) = &s.qr {
                if shown.as_ref() != Some(code) {
                    show_qr(&qr, code);
                    shown = Some(code.clone());
                }
                qr.set_visible(true);
            } else {
                qr.set_visible(false);
            }
            if let Some(pairing) = &s.pairing_code {
                code.set_label(&pairing_code(pairing));
                code.set_visible(true);
                code_help.set_visible(true);
            }
            if number_refused(&s) {
                ask.set_sensitive(true);
            }
            status.set_label(words(&s));
            refresh.set_visible(can_retry(&s));
            if let Some((jid, name)) = s.account.clone()
                && s.state == "connected"
            {
                let (state, connector) = (state.clone(), started.clone());
                let info = on_tokio(async move { keep(&state, connector, &jid, &name).await }).await;
                linked.set(true);
                if let Some(dialog) = dialog_weak.upgrade() {
                    dialog.close();
                }
                done(info);
                return;
            }
            if s.exited || closed.get() {
                return;
            }
            if changes.changed().await.is_err() {
                return;
            }
        }
    });
}

pub fn show_qr(area: &gtk::DrawingArea, code: &str) {
    let Ok(qr) = qrcode::QrCode::new(code.as_bytes()) else { return };
    let width = qr.width();
    area.set_draw_func(move |_, cr, w, h| {
        cr.set_antialias(gtk::cairo::Antialias::None);
        let module = (w.min(h) as f64 / (width + 8) as f64).floor().max(1.0);
        let side = module * (width + 8) as f64;
        let x = ((w as f64 - side) / 2.0).floor();
        let y = ((h as f64 - side) / 2.0).floor();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.rectangle(x, y, side, side);
        let _ = cr.fill();
        cr.set_source_rgb(0.0, 0.0, 0.0);
        for row in 0..width {
            for col in 0..width {
                if qr[(col, row)] == qrcode::Color::Dark {
                    cr.rectangle(x + (col + 4) as f64 * module, y + (row + 4) as f64 * module, module, module);
                }
            }
        }
        let _ = cr.fill();
    });
    area.queue_draw();
}
