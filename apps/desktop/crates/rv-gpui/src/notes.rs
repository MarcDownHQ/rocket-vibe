//! The notes of a room, beside its messages.

use crate::chat::ChatPage;
use gpui_kit::*;

#[derive(Default)]
pub struct State {}

impl ChatPage {
    pub fn notes_shown(&self) -> bool {
        false
    }

    pub fn notes_available(&self) -> bool {
        false
    }

    pub fn hide_notes(&mut self, _: &mut Context<Self>) {}

    pub fn open_notes(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    /// Shown or hidden, as back and forward left them.
    pub fn show_notes_state(&mut self, _open: bool, _: &mut Window, _: &mut Context<Self>) {}

    pub fn leave_notes_of_another_room(&mut self, _rid: &str, _: &mut Context<Self>) {}

    pub fn notes_pane(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<AnyElement> {
        None
    }
}
