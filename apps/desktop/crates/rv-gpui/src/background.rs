//! Life beyond the window, on Windows and macOS: closing it keeps the app
//! running (the tray icon or the dock brings it back), the app can start at
//! login without it, and Quit (tray menu, Cmd+Q, Ctrl+Q) really leaves. On
//! Linux, closing quits: its desktops agree on no tray.

use std::cell::Cell;

use gpui_kit::*;
pub use rv_desktop::background::*;
use rv_desktop::i18n::t;

use crate::instance::{Request, Sender};
use crate::window;

thread_local! {
    static QUITTING: Cell<bool> = const { Cell::new(false) };
    static HIDDEN_START: Cell<bool> = const { Cell::new(false) };
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
}

actions!(rocket_vibe, [Quit]);

pub fn set_keep_running(on: bool, _: &mut App) {
    rv_desktop::background::set_keep_running(on);
    tray();
}

/// Reads `--background`: the first window then stays hidden, when something
/// can bring it back.
pub fn take_flag(args: &mut Vec<String>) {
    let before = args.len();
    args.retain(|arg| arg != rv_native::BACKGROUND_FLAG);
    HIDDEN_START.set(args.len() != before && keep_running());
}

/// Once, for the first window.
pub fn start_hidden() -> bool {
    let hidden = HIDDEN_START.replace(false);
    HIDDEN.set(hidden);
    if hidden {
        println!("background: started without the window");
    }
    hidden
}

pub fn quitting() -> bool {
    QUITTING.get()
}

/// Closes the window for real and leaves.
pub fn quit(cx: &mut App) {
    QUITTING.set(true);
    if window::app(cx).is_none() {
        return cx.quit();
    }
    window::with(cx, |app, window, cx| {
        app.close(window, cx);
        cx.quit();
    });
}

/// Whether the app runs without its window on screen.
pub fn hidden() -> bool {
    HIDDEN.get()
}

/// The window put away while the app runs on.
pub fn hide(window: &mut Window, cx: &mut App) {
    crate::native_security::hidden(window, cx);
    HIDDEN.set(true);
    #[cfg(windows)]
    {
        let _ = cx;
        rv_native::show_window(handle(window), false);
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        cx.hide();
    }
}

/// The window shown again, in front.
pub fn present(window: &mut Window, cx: &mut App) {
    HIDDEN.set(false);
    #[cfg(windows)]
    rv_native::show_window(handle(window), true);
    cx.activate(true);
    window.activate_window();
}

/// The window's own handle, for what rv-native does with it.
#[cfg(windows)]
pub fn handle(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => 0,
    }
}

/// The notification-area icon, while the app keeps running without its window.
fn tray() {
    let labels = rv_native::TrayLabels { open: t("tray.open"), quit: t("tray.quit") };
    rv_native::tray(keep_running().then_some(labels));
}

/// Quit, the tray, and on Windows the later launches, wired to the app.
pub fn install(requests: Sender<Request>, cx: &mut App) {
    cx.on_action(|_: &Quit, cx| quit(cx));
    let keystroke = if cfg!(target_os = "macos") { "cmd-q" } else { "ctrl-q" };
    cx.bind_keys([KeyBinding::new(keystroke, Quit, None)]);
    #[cfg(target_os = "macos")]
    cx.set_menus([Menu::new("RocketVibe").items([MenuItem::action(t("tray.quit"), Quit)])]);
    // macOS tells GPUI itself of a click on the dock and of a link.
    #[cfg(windows)]
    rv_native::app_events(std::rc::Rc::new(move |event| {
        let _ = requests.send(match event {
            rv_native::AppEvent::Show => Request::Show,
            rv_native::AppEvent::Quit => Request::Quit,
            rv_native::AppEvent::Open(link) => Request::Open(vec![link]),
        });
    }));
    #[cfg(not(windows))]
    drop(requests);
    tray();
}
