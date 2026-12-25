//! A message's menu: what can be done with it here, by me.

use gpui_kit::*;
use rv_core::actions::Action;
use rv_core::session::Session;
use rv_core::store::MessageRow;
use std::sync::Arc;

use crate::chat::ChatPage;

/// The room a message is in, as its actions depend on it.
#[derive(Clone, Default)]
pub struct RoomContext {
    pub rid: String,
    pub name: String,
    pub read_only: bool,
    pub encrypted: bool,
    pub in_thread: bool,
}

pub async fn allowed(_: &Arc<Session>, _: &MessageRow, _: &RoomContext) -> Vec<Action> {
    Vec::new()
}

pub fn open(
    _: &mut ChatPage,
    _: MessageRow,
    _at: Point<Pixels>,
    _: RoomContext,
    _: &mut Window,
    _: &mut Context<ChatPage>,
) {
}
