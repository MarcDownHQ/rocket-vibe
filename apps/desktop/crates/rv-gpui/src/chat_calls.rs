//! Calls of the open account: joining, ringing.

use crate::chat::ChatPage;
use gpui_kit::*;

impl ChatPage {
    pub fn open_call_in(
        &mut self,
        _url: &str,
        _room: &str,
        _rid: Option<String>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    pub fn end_call_ring(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}
