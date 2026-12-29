//! Adding a WhatsApp account: a dialog showing the QR the phone scans, on a
//! new sealed state (`rv_desktop::whatsapp_link`). Closing it, however it
//! closes, stops the attempt and erases its state.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use qrcode::QrCode;
use rv_core::session::SessionInfo;
use rv_core::whatsapp::{self, Connector};
use rv_desktop::i18n::t;
use rv_desktop::on_tokio;
pub use rv_desktop::whatsapp_link::adopt_pilot;
use rv_desktop::whatsapp_link::{abandon, can_retry, linked, number_refused, pairing_code, start, status};

use crate::assets::icon;
use crate::style::{self, fs, readable};
use crate::ui::{self, Pressable, icon_button};
use crate::widgets;

pub struct LinkDialog {
    connector: Option<Arc<Connector>>,
    status: &'static str,
    qr: Option<(String, Arc<QrCode>)>,
    /// Asking again may help: the button that does is shown.
    retry: bool,
    number: Entity<InputState>,
    /// "Link with a phone number" is unfolded.
    by_number: bool,
    asked: bool,
    code: Option<SharedString>,
    done: bool,
    scroll: ScrollHandle,
}

impl EventEmitter<SessionInfo> for LinkDialog {}

/// Opens the dialog; it emits the account once the phone linked it and it is saved.
pub fn open(window: &mut Window, cx: &mut App) -> Entity<LinkDialog> {
    let dialog = cx.new(|cx| LinkDialog::new(window, cx));
    ui::dialog(t("wa.link_title"), 420., dialog.clone(), window, cx);
    dialog
}

impl LinkDialog {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let number = cx.new(|cx| InputState::new(window, cx).placeholder("+33 6 12 34 56 78"));
        cx.subscribe(&number, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.ask_code(cx);
            }
        })
        .detach();
        let mut dialog = LinkDialog {
            connector: None,
            status: t("wa.connecting"),
            qr: None,
            retry: false,
            number,
            by_number: false,
            asked: false,
            code: None,
            done: false,
            scroll: ScrollHandle::new(),
        };
        match whatsapp::new_state_id() {
            Ok(state) => dialog.link(state, window, cx),
            Err(_) => dialog.status = t("wa.start_failed"),
        }
        dialog
    }

    fn link(&mut self, state: String, window: &mut Window, cx: &mut Context<Self>) {
        let half_made = state.clone();
        cx.on_release(move |this, _| {
            if !this.done {
                let connector = this.connector.take();
                ui::fire(async move { abandon(connector, &half_made).await });
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let asked = state.clone();
            let connector = match on_tokio(async move { start(&asked).await }).await {
                Ok(connector) => connector,
                Err(_) => {
                    let _ = this.update(cx, |this, cx| {
                        this.status = t("wa.start_failed");
                        cx.notify();
                    });
                    return;
                }
            };
            let kept = this.update(cx, |this, _| this.connector = Some(connector.clone()));
            if kept.is_err() {
                // Closed while the helper started: its state was erased under it.
                on_tokio(async move { abandon(Some(connector), &state).await }).await;
                return;
            }
            let mut changes = connector.subscribe();
            loop {
                let now = connector.snapshot();
                let account = now.account.clone().filter(|_| now.state == "connected");
                if this.update(cx, |this, cx| this.follow(&now, cx)).is_err() {
                    return;
                }
                if let Some((jid, name)) = account {
                    if this.update(cx, |this, _| this.done = true).is_err() {
                        return;
                    }
                    let info = on_tokio(async move { linked(&state, connector, &jid, &name).await }).await;
                    let _ = this.update_in(cx, |_, window, cx| {
                        window.close_dialog(cx);
                        cx.emit(info);
                    });
                    return;
                }
                if now.exited || changes.changed().await.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn follow(&mut self, now: &whatsapp::Snapshot, cx: &mut Context<Self>) {
        match &now.qr {
            Some((code, _)) if self.qr.as_ref().is_none_or(|(shown, _)| shown != code) => {
                self.qr = QrCode::new(code.as_bytes()).ok().map(|qr| (code.clone(), Arc::new(qr)));
            }
            Some(_) => {}
            None => self.qr = None,
        }
        if let Some(code) = &now.pairing_code {
            self.code = Some(pairing_code(code).into());
        }
        if number_refused(now) {
            self.asked = false;
        }
        self.status = status(now);
        self.retry = can_retry(now);
        cx.notify();
    }

    fn ask_code(&mut self, cx: &mut Context<Self>) {
        let digits: String = self.number.read(cx).value().chars().filter(char::is_ascii_digit).collect();
        let Some(connector) = self.connector.as_ref().filter(|_| !digits.is_empty() && !self.asked) else { return };
        self.asked = connector.pair_phone(digits).is_ok();
        cx.notify();
    }

    fn number_box(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let field = widgets::field(&self.number).aria_label(t("wa.pair_number"));
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(caption(t("wa.pair_number_help")))
            .child(widgets::pill(&self.number, window, cx).child(field))
            .child(
                div().flex().justify_center().child(
                    Button::new("ask-code")
                        .label(t("wa.pair_number_ask"))
                        .disabled(self.asked || self.connector.is_none())
                        .on_click(cx.listener(|this, _, _, cx| this.ask_code(cx))),
                ),
            )
            .when_some(self.code.clone(), |form, code| {
                let copied = code.to_string();
                form.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .font_family(style::DISPLAY)
                                .font_weight(style::BLACK)
                                .text_size(fs(28.))
                                .child(readable(code)),
                        )
                        .child(icon_button("copy-pairing-code", IconName::Copy, t("actions.copy")).on_click(
                            move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone())),
                        )),
                )
                .child(div().text_center().text_size(fs(14.)).child(readable(t("wa.pair_code_help"))))
            })
    }
}

fn caption(text: &'static str) -> Div {
    div().text_size(fs(12.)).text_color(rgb(style::MUTED)).child(readable(text))
}

/// The side of a module, and where the code starts in `room`, for a code
/// `width` modules wide with the four empty ones a reader needs around it.
fn module(room: f32, width: usize) -> (f32, f32) {
    let across = (width + 8) as f32;
    let side = (room / across).floor().max(1.);
    (side, ((room - side * across) / 2.).floor())
}

/// A QR code as large as whole pixels allow: no scan fails on a blurred edge.
fn qr_code(code: Arc<QrCode>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let scale = window.scale_factor();
            let width = code.width();
            let (side, start) = module(f32::from(bounds.size.width) * scale, width);
            let place = |x: f32, y: f32, w: f32, h: f32| Bounds {
                origin: bounds.origin + point(px((start + x * side) / scale), px((start + y * side) / scale)),
                size: size(px(w * side / scale), px(h * side / scale)),
            };
            let across = (width + 8) as f32;
            window.paint_quad(gpui_kit::fill(place(0., 0., across, across), rgb(0xFFFFFF)));
            for row in 0..width {
                let mut from = 0;
                while from < width {
                    let dark = |col: usize| col < width && code[(col, row)] == qrcode::Color::Dark;
                    let run = (from..).take_while(|&col| dark(col)).count();
                    if run > 0 {
                        let bar = place((from + 4) as f32, (row + 4) as f32, run as f32, 1.);
                        window.paint_quad(gpui_kit::fill(bar, rgb(0x000000)));
                    }
                    from += run + 1;
                }
            }
        },
    )
    .size(px(260.))
}

impl Render for LinkDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let turned = if self.by_number { IconName::ChevronDown } else { IconName::ChevronRight };
        div()
            .id("whatsapp-link")
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(16.))
            .px(px(8.))
            .child(div().text_center().text_size(fs(14.)).child(readable(t("wa.link_help"))))
            .children(self.qr.as_ref().map(|(_, code)| {
                div().id("qr").role(Role::Image).aria_label(t("wa.qr")).flex_none().child(qr_code(code.clone()))
            }))
            .child(div().text_center().text_size(fs(14.)).text_color(rgb(style::MUTED)).child(readable(self.status)))
            .when(self.retry, |form| {
                form.child(Button::new("reconnect").label(t("wa.reconnect")).on_click(cx.listener(|this, _, _, cx| {
                    this.retry = false;
                    if let Some(connector) = &this.connector {
                        let _ = connector.reconnect();
                    }
                    cx.notify();
                })))
            })
            .child(
                div()
                    .id("by-number")
                    .pressable(Role::Button)
                    .aria_label(t("wa.pair_number"))
                    .aria_expanded(self.by_number)
                    .self_start()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_size(fs(14.))
                    .child(icon(turned).size(px(16.)))
                    .child(readable(t("wa.pair_number")))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.by_number = !this.by_number;
                        cx.notify();
                    })),
            )
            .when(self.by_number, |form| form.child(self.number_box(window, cx)))
            .child(caption(t("wa.local")).text_center())
            .vertical_scrollbar(&self.scroll)
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_code_is_drawn_in_whole_pixels_and_centred() {
        assert_eq!(module(260., 57), (4., 0.));
        assert_eq!(module(260., 53), (4., 8.));
        assert_eq!(module(20., 57), (1., -23.));
    }
}
