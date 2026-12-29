//! The password that opens a Rocket.Chat account's encrypted rooms for this
//! session. The dialog stays up until it works.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::e2e::E2eError;
use rv_core::session::{Session, UnlockError};
use rv_desktop::i18n::t;

use crate::assets::icon;
use crate::panels;
use crate::style::{self, fs, readable};
use crate::ui::{self, Tasks};

struct Unlock {
    session: Arc<Session>,
    password: Entity<InputState>,
    error: Option<&'static str>,
    busy: bool,
}

pub fn ask(session: &Arc<Session>, window: &mut Window, cx: &mut App) {
    let password = cx.new(|cx| InputState::new(window, cx).placeholder(t("e2e.password")).masked(true));
    let view = cx.new(|cx| {
        cx.subscribe_in(&password, window, |this: &mut Unlock, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit(window, cx);
            }
        })
        .detach();
        Unlock { session: session.clone(), password: password.clone(), error: None, busy: false }
    });
    panels::open(t("e2e.title"), 400., view, &password, window, cx);
}

impl Unlock {
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let (session, typed) = (self.session.clone(), self.password.read(cx).value().to_string());
        cx.work_in(window, async move { session.e2e_unlock(&typed).await }, |this, result, window, cx| {
            this.busy = false;
            this.error = Some(match result {
                Ok(()) => return window.close_dialog(cx),
                Err(UnlockError::Key(E2eError::WrongPassword)) => "e2e.wrong",
                Err(UnlockError::Key(E2eError::NoKeys)) => "e2e.no_keys",
                Err(_) => "e2e.failed",
            });
            this.password.update(cx, |password, cx| password.focus(window, cx));
            cx.notify();
        });
    }
}

impl Render for Unlock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().flex().justify_center().child(icon(IconName::Lock).size(px(34.)).text_color(rgb(style::CYAN))))
            .child(panels::sub(t("e2e.body")).text_center())
            .child(Input::new(&self.password).aria_label(t("e2e.password")).mask_toggle())
            .children(self.error.map(|error| {
                div()
                    .text_center()
                    .text_size(fs(14.))
                    .font_weight(style::BOLD)
                    .text_color(rgb(style::DANGER))
                    .child(readable(t(error)))
            }))
            .child(
                div().flex().justify_end().child(
                    ui::action_button("unlock", t("e2e.unlock"))
                        .when(self.busy, |button| button.opacity(0.5))
                        .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                ),
            )
    }
}
