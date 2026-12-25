//! The message field of a room or a thread.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_desktop::i18n::t;

use crate::assets::icon;
use crate::attach::Picked;
use crate::composer_quotes;
use crate::style::{self, fs};
use crate::ui::{icon_button, tip};

/// Files leaving the composer, each with its description.
#[derive(Clone)]
pub struct Outgoing {
    pub items: Vec<(Picked, String)>,
    pub caption: String,
    pub original: bool,
}

pub enum ComposerEvent {
    Submit(String),
    /// Up in an empty field: my last message is edited.
    EditLast,
    Error(SharedString),
    SendFiles(Outgoing),
}

struct Reply {
    name: String,
    preview: String,
    link: String,
}

pub struct Composer {
    field: Entity<TextareaState>,
    chat: Option<Chat>,
    rid: String,
    thread: Option<String>,
    reply: Option<Reply>,
    pub(crate) quotes: composer_quotes::State,
}

impl EventEmitter<ComposerEvent> for Composer {}

impl Composer {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            TextareaState::new(window, cx).auto_grow(1, 8).submit_on_enter(true).placeholder(t("composer.placeholder"))
        });
        cx.subscribe_in(&field, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { shift: false, .. } => this.submit(window, cx),
            InputEvent::Change => {
                this.save_private_draft(this.text(cx));
                cx.notify();
            }
            _ => {}
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.mask_ordinary_quote(cx);
            }
        })
        .detach();
        Composer { field, chat: None, rid: String::new(), thread: None, reply: None, quotes: Default::default() }
    }

    /// The room, or the thread of it, the next message goes to.
    pub fn bind(&mut self, chat: &Chat, rid: &str, thread: Option<&str>, _: &mut Window, cx: &mut Context<Self>) {
        self.chat = Some(chat.clone());
        self.rid = rid.to_owned();
        self.thread = thread.map(str::to_owned);
        self.forget_quote();
        self.reply = None;
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.field.update(cx, |field, cx| field.focus(window, cx));
    }

    pub fn text(&self, cx: &App) -> String {
        self.field.read(cx).value().to_string()
    }

    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.set_value(text.to_owned(), window, cx));
        cx.notify();
    }

    /// A text that could not leave comes back, unless something else was typed.
    pub fn put_back(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.text(cx).is_empty() {
            self.set_text(text, window, cx);
        }
    }

    pub fn set_reply(&mut self, name: &str, preview: &str, link: String, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_quote();
        self.reply = Some(Reply { name: name.to_owned(), preview: preview.to_owned(), link });
        self.focus(window, cx);
        cx.notify();
    }

    /// The words of the reply under way change; what it answers does not.
    pub(crate) fn show_reply(&mut self, name: &str, preview: &str, cx: &mut Context<Self>) {
        if let Some(reply) = &mut self.reply {
            reply.name = name.to_owned();
            reply.preview = preview.to_owned();
            cx.notify();
        }
    }

    pub fn clear_reply(&mut self, cx: &mut Context<Self>) {
        self.forget_quote();
        self.reply = None;
        cx.notify();
    }

    /// Files waiting above the field for their descriptions.
    pub fn stage(&mut self, _: Vec<Picked>, _: &mut Window, _: &mut Context<Self>) {}

    /// A message only I see, above the field.
    pub fn show_private(
        &mut self,
        _text: &str,
        _attachments: Option<&str>,
        _post_id: Option<&str>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if text.trim().is_empty() {
            return;
        }
        let text = match self.reply.take_if(|reply| !reply.link.is_empty()) {
            Some(reply) => format!("[ ]({}) {text}", reply.link),
            None => text,
        };
        self.set_text("", window, cx);
        cx.emit(ComposerEvent::Submit(text));
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.field.read(cx).focus_handle(cx).is_focused(window);
        let ready = !self.text(cx).trim().is_empty();
        let field = self.field.clone();
        div()
            .flex_none()
            .px(px(16.))
            .pb(px(14.))
            .pt(px(4.))
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "up" && field.read(cx).value().is_empty() {
                    cx.stop_propagation();
                    cx.emit(ComposerEvent::EditLast);
                }
            }))
            .children(self.reply.as_ref().map(|reply| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pb(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(fs(13.))
                            .text_color(rgb(style::MUTED))
                            .child(format!("{}: {}", reply.name, reply.preview)),
                    )
                    .child(
                        icon_button("reply-off", IconName::X, t("actions.cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.clear_reply(cx))),
                    )
            }))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(20.))
                    .border(px(1.5))
                    .border_color(rgb(if focused { style::CYAN } else { style::BORDER }))
                    .bg(rgb(style::CARD))
                    .text_size(fs(15.))
                    .child(div().flex_1().min_w_0().child(Textarea::new(&self.field).appearance(false)))
                    .child(
                        div()
                            .id("send")
                            .role(Role::Button)
                            .aria_label(t("composer.send"))
                            .flex_none()
                            .size(px(36.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(style::accent_gradient(135.))
                            .tooltip(tip(t("composer.send")))
                            .map(|send| if ready { send.cursor_pointer() } else { send.opacity(0.45) })
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                            .child(icon(IconName::ArrowUp).size(px(20.)).text_color(rgb(style::INK))),
                    ),
            )
    }
}
