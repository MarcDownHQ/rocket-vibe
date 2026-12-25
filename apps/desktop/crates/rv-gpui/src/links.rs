//! Following a link of a message: ours (`rv-user:`, `rv-room:`) in the app,
//! any other in the browser.

use gpui_kit::*;

pub fn open(uri: &str, window: &mut Window, cx: &mut App) {
    if let Some(chat) = crate::window::chat(cx) {
        if let Some(username) = uri.strip_prefix("rv-user:") {
            return chat.update(cx, |chat, cx| chat.show_profile(username, false, window, cx));
        }
        if let Some(name) = uri.strip_prefix("rv-room:") {
            return chat.update(cx, |chat, cx| chat.open_room_named(name, window, cx));
        }
    }
    open_uri(uri, cx);
}

/// Opens an address in the app the system has for it. Never a local file or a script.
pub fn open_uri(uri: &str, cx: &mut App) {
    let safe = url::Url::parse(uri).is_ok_and(|url| !matches!(url.scheme(), "file" | "javascript" | "data"));
    if safe {
        cx.open_url(uri);
    }
}
