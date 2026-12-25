//! Creating a room: its name, Private (on by default), a voice channel where
//! the server offers voice, and Create. The same form serves a Vibez server's
//! new room and a Rocket.Chat channel or private group (`open`); the caller's
//! `Create` does the server call and opens the room.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_desktop::i18n::t;

use crate::ui;
use crate::{kept, panels};

/// Creates the room named so, private or not, a voice channel or not, and
/// opens it; a refusal is the catalog key of its reason.
pub type Create = Rc<dyn Fn(String, bool, bool, &mut Window, &mut App) -> Task<Result<(), SharedString>>>;

/// The form. Success closes the dialog it is in; a refusal says why and keeps
/// what was typed.
pub struct NewChannel {
    /// What `kept` knows it by.
    form: String,
    pub name: Entity<InputState>,
    private: bool,
    /// None where the server has no voice.
    voice: Option<bool>,
    busy: bool,
    create: Create,
}

impl NewChannel {
    /// `account` keeps apart what was typed for each.
    pub fn new(account: &str, voice: bool, create: Create, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = panels::field(t("native.room_name"), window, cx);
        cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        let form = format!("channel {account}");
        kept::keep(&form, "name", &name, window, cx);
        NewChannel { form, name, private: true, voice: voice.then_some(false), busy: false, create }
    }

    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed(cx);
        if name.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let created = (self.create)(name, self.private, self.voice == Some(true), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let created = created.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                cx.notify();
                match created {
                    Ok(()) => {
                        kept::forget(&this.form, cx);
                        window.close_dialog(cx);
                    }
                    Err(key) => ui::toast(t(&key), window, cx),
                }
            });
        })
        .detach();
    }
}

impl Render for NewChannel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.typed(cx).is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(Input::new(&self.name).aria_label(t("native.room_name")))
            .child(
                panels::boxed()
                    .child(panels::setting(
                        t("native.private"),
                        None,
                        Switch::new("private").checked(self.private).accessibility_label(t("native.private")).on_click(
                            cx.listener(|this, on: &bool, _, cx| {
                                this.private = *on;
                                cx.notify();
                            }),
                        ),
                    ))
                    .when_some(self.voice, |rows, voice| {
                        rows.child(panels::line()).child(panels::setting(
                            t("voice_session.channel"),
                            Some(t("voice_session.channel_hint")),
                            Switch::new("voice")
                                .checked(voice)
                                .accessibility_label(t("voice_session.channel"))
                                .on_click(cx.listener(|this, on: &bool, _, cx| {
                                    this.voice = Some(*on);
                                    cx.notify();
                                })),
                        ))
                    }),
            )
            .child(
                Button::new("create")
                    .primary()
                    .label(t("native.create"))
                    .disabled(empty || self.busy)
                    .loading(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            )
    }
}

/// "Create a channel" on a Rocket.Chat account: the form alone.
pub fn open(
    account: &str,
    create: impl Fn(String, bool, bool, &mut Window, &mut App) -> Task<Result<(), SharedString>> + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| NewChannel::new(account, false, Rc::new(create), window, cx));
    let name = form.read(cx).name.clone();
    panels::open(t("rooms.new_channel"), 420., form, &name, window, cx);
}
