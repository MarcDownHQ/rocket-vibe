//! Following a link of a message: ours (`rv-user:`, `rv-room:`) in the app,
//! any other in the browser.

use std::path::PathBuf;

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

/// Opens a file already on disk in the app the system has for it; `answer`
/// hears whether there is one.
pub fn open_file<T: 'static>(
    path: PathBuf,
    cx: &mut Context<T>,
    answer: impl FnOnce(&mut T, bool, &mut Context<T>) + 'static,
) {
    #[cfg(windows)]
    {
        cx.open_with_system(&path);
        crate::ui::Tasks::work(cx, async { true }, answer);
    }
    #[cfg(not(windows))]
    crate::ui::Tasks::work(cx, launch(path), answer);
}

/// The launcher may stay as long as the app it starts: only an early failure counts.
#[cfg(not(windows))]
async fn launch(path: PathBuf) -> bool {
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let Ok(mut child) = tokio::process::Command::new(program).arg(path).spawn() else { return false };
    match tokio::time::timeout(std::time::Duration::from_secs(3), child.wait()).await {
        Ok(ended) => ended.is_ok_and(|status| status.success()),
        Err(_) => true,
    }
}
