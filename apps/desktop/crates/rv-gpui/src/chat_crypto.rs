//! End-to-end encrypted rooms of a Vibez server.

use crate::chat::ChatPage;
use crate::thread::ThreadPage;
use gpui_kit::*;
use rv_core::native::crypto::enrollment::rooms::messages::Access;
use rv_core::store::MessageRow;

#[derive(Default)]
pub struct State {}

impl State {
    pub fn ready(&self) -> bool {
        false
    }

    /// What the open private view reads its room with.
    pub fn access(&self) -> Option<Access> {
        None
    }

    pub fn rows(&self) -> Vec<MessageRow> {
        Vec::new()
    }
}

#[derive(Default)]
pub struct ThreadState {}

impl ThreadState {
    pub fn access(&self) -> Option<Access> {
        None
    }
}

impl ChatPage {
    pub fn close_native_crypto(&mut self, _: &mut Context<Self>) {}
}

impl ThreadPage {
    pub fn close_private(&mut self, _: &mut Context<Self>) {}
}
