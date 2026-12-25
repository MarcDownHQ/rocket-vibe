//! The threads I follow with something new, over the room list.

use gpui_kit::*;
use rv_core::provider::Chat;

pub enum InboxEvent {
    Shown(bool),
    Open(String, String),
    Failed(String),
    Activity,
}

pub struct ThreadInbox {
    source: Option<Chat>,
}

impl EventEmitter<InboxEvent> for ThreadInbox {}

impl ThreadInbox {
    pub fn new(_: &mut Context<Self>) -> Self {
        ThreadInbox { source: None }
    }

    pub fn set_source(&mut self, source: Option<Chat>, cx: &mut Context<Self>) {
        self.source = source;
        cx.notify();
    }

    pub fn on_window_active(&mut self, _: &mut Context<Self>) {}

    /// A Vibez session read up to `cursor`.
    pub fn on_sync(&mut self, _cursor: Option<String>, _: &mut Context<Self>) {}

    pub fn schedule_refresh(&mut self, _: &mut Context<Self>) {}

    /// Its rows at the top of the room list.
    pub fn entries(&self, _: &mut Window, _: &mut Context<Self>) -> Vec<AnyElement> {
        Vec::new()
    }
}

impl Render for ThreadInbox {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
