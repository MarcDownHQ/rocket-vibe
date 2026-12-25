//! The page on a Vibez account.

use std::sync::Arc;

use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::store::{MessageRow, RoomRow};
use rv_desktop::i18n::t;

use crate::chat::{ChatPage, OpenRoom};
use crate::rows::RowEvent;
use crate::thread::ThreadPage;

#[derive(Default)]
pub struct State {}

impl State {
    pub fn forget_pending(&mut self) {}
}

pub fn native_error_key(code: &str) -> &'static str {
    match code {
        "server_identity_changed" => "native.identity_changed",
        "session_rejected" => "login.expired",
        "offline" => "native.offline",
        "revision_conflict" => "native.message_changed",
        "message_action_pending" => "native.action_pending",
        "user_not_found" => "native.user_missing",
        "room_rate_limited" => "native.room_rate_limited",
        "member_rate_limited" => "native.member_rate_limited",
        "membership_limit" => "native.membership_limit",
        "member_membership_limit" => "native.member_membership_limit",
        "bot_encrypted_room" | "crypto_bot_member" => rv_core::native::bots::error_key(code, 409),
        _ => "native.error",
    }
}

pub async fn set_presence(_: &Arc<NativeSession>, _: &'static str) -> Result<String, rv_core::native::Error> {
    Ok(String::new())
}

impl ChatPage {
    pub fn native_error(&self, error: &rv_core::native::Error, cx: &mut App) {
        self.toast(t(native_error_key(error.code())), cx);
    }

    pub fn native_rooms(&self) -> Vec<RoomRow> {
        Vec::new()
    }

    pub fn open_native_room(&mut self, _rid: &str, _: &mut Window, _: &mut Context<Self>) {}

    pub fn schedule_native_read(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    pub fn native_row_event(&mut self, _: &RowEvent, _in_thread: bool, _: &mut Window, _: &mut Context<Self>) {}

    /// The next page of older (or newer) messages; whether there was one.
    pub fn native_history(&mut self, _older: bool, _: &mut Context<Self>) -> Task<bool> {
        Task::ready(false)
    }

    pub fn reload_native_messages(&mut self, _: &Arc<NativeSession>, _: &OpenRoom, _: &mut Context<Self>) {}

    pub fn send_native(&mut self, _: &OpenRoom, _text: &str, _: &mut Window, _: &mut Context<Self>) {}

    pub fn send_native_in_thread(
        &mut self,
        _: &Entity<ThreadPage>,
        _text: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    pub fn native_conversation(&mut self, _invite: bool, _: &mut Window, _: &mut Context<Self>) {}

    pub fn open_native_thread(&mut self, _root: &str, _: &mut Window, _: &mut Context<Self>) {}

    pub fn start_native_edit(&mut self, _: &MessageRow, _in_thread: bool, _: &mut Window, _: &mut Context<Self>) {}

    pub fn start_native_reply(&mut self, _: &MessageRow, _in_thread: bool, _: &mut Window, _: &mut Context<Self>) {}

    pub fn native_room_menu(&mut self, _: &RoomRow, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) {}

    pub fn native_opened(&mut self, _: Arc<NativeSession>, _: &mut Window, _: &mut Context<Self>) {}

    pub fn reset_native(&mut self, _: &mut Context<Self>) {}

    pub fn native_writable(&self) -> bool {
        true
    }

    pub fn native_search_available(&self) -> bool {
        false
    }

    pub fn on_native_change(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    pub fn on_native_rooms(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

impl ThreadPage {
    pub fn reload_native(&mut self, _: &Arc<NativeSession>, _: &mut Context<Self>) {}
}
