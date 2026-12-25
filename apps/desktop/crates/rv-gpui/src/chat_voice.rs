//! Voice channels and calls of a Vibez server, in the page.

use crate::chat::ChatPage;
use gpui_kit::*;

pub struct State {}

impl State {
    pub fn new(_: &mut Window, _: &mut Context<ChatPage>) -> Self {
        State {}
    }
}

impl ChatPage {
    pub fn reset_voice(&mut self, _: &mut Context<Self>) {}

    /// Who is in a voice channel, under its row in the room list.
    pub fn voice_members(&self, _rid: &str, _: &mut Window, _: &mut Context<Self>) -> Option<AnyElement> {
        None
    }

    /// The call going on, at the foot of the room list.
    pub fn voice_bar(&self, _: &mut Window, _: &mut Context<Self>) -> Option<AnyElement> {
        None
    }

    pub fn voice_page(&self, _: &mut Window, _: &mut Context<Self>) -> AnyElement {
        div().into_any_element()
    }

    pub fn voice_call_label(&self) -> Option<SharedString> {
        None
    }

    pub fn voice_call(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    pub fn join_voice(&mut self, _rid: &str, _ring: bool, _: &mut Window, _: &mut Context<Self>) {}

    pub fn voice_channel_opened(&mut self, _rid: &str, _: &mut Window, _: &mut Context<Self>) {}
}
