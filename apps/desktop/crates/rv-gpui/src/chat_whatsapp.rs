//! The page on a WhatsApp account.

use gpui_kit::*;
use rv_core::session::Connection;
use rv_core::store::RoomRow;
use rv_core::whatsapp_session::WaSession;
use std::sync::Arc;

use crate::chat::ChatPage;
use crate::rows::RowEvent;

#[derive(Default)]
pub struct State {}

impl ChatPage {
    pub fn whatsapp_connection(&self) -> Connection {
        self.whatsapp_session().map_or(Connection::Offline, |session| session.connection())
    }

    pub fn whatsapp_room_menu(&mut self, _: &RoomRow, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) {}

    pub fn whatsapp_call(&mut self, _: Arc<WaSession>, _rid: &str, _room: &str, _: &mut Window, _: &mut Context<Self>) {
    }

    pub fn whatsapp_opened(&mut self, _: &Arc<WaSession>, _: &mut Window, _: &mut Context<Self>) {}

    pub fn reload_whatsapp_messages(&mut self, _: &Arc<WaSession>, _rid: &str, _: &mut Context<Self>) {}

    pub fn open_whatsapp_room(&mut self, _rid: &str, _: &mut Window, _: &mut Context<Self>) {}

    pub fn schedule_whatsapp_read(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    pub fn send_whatsapp(&mut self, _text: &str, _: &mut Window, _: &mut Context<Self>) {}

    pub fn whatsapp_row_event(&mut self, _: &RowEvent, _: &mut Window, _: &mut Context<Self>) {}

    pub fn edit_last_whatsapp(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    pub fn on_whatsapp_change(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    /// Online while the window is in front.
    pub fn whatsapp_presence(&self, _: &Window) {}
}
