//! Ctrl+K: any room by its name.

use gpui_kit::*;

use crate::chat::ChatPage;
use crate::room_picker::{self, Kind, RoomPicker};

/// The switcher on screen: Ctrl+K again does not open a second one.
#[derive(Default)]
struct Open(Option<WeakEntity<RoomPicker>>);

impl Global for Open {}

pub fn open(page: &mut ChatPage, window: &mut Window, cx: &mut Context<ChatPage>) {
    if cx.default_global::<Open>().0.as_ref().is_some_and(|open| open.upgrade().is_some()) {
        return;
    }
    let Some(chat) = page.chat.clone() else { return };
    let page_ = cx.weak_entity();
    let picked = move |rid: &str, window: &mut Window, cx: &mut App| {
        let _ = page_.update(cx, |page, cx| {
            // The account may have changed while the dialog was open.
            if page.has_room(rid) {
                page.pick_room(rid, window, cx);
            }
        });
    };
    let kind = Kind {
        title: "switcher.title",
        placeholder: "switcher.placeholder",
        none: "switcher.none",
        matches: rv_core::rooms::switcher_matches,
        walks: true,
    };
    let view = room_picker::open(kind, chat, page.rooms.clone(), picked, window, cx);
    cx.set_global(Open(Some(view.downgrade())));
}
