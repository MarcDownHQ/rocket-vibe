//! The windows' title and buttons, drawn by the app: always on Windows and
//! macOS, in its colours, and on Linux where the desktop leaves them to the app
//! (GNOME on Wayland), with the buttons the desktop asks for.

use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::style::{self, Sans, fs, readable};

pub fn options(title: impl Into<SharedString>) -> Option<TitlebarOptions> {
    let ours = if cfg!(target_os = "linux") { TitlebarOptions::default() } else { TitleBar::title_bar_options() };
    Some(TitlebarOptions { title: Some(title.into()), ..ours })
}

/// The app moves the window itself where it draws the title.
pub const OWNS_DRAG: bool = cfg!(target_os = "macos");

fn wanted(window: &Window) -> bool {
    let app_draws = cfg!(not(target_os = "linux")) || matches!(window.window_decorations(), Decorations::Client { .. });
    app_draws && !window.is_fullscreen()
}

/// A window's content under its title. `leave` is what the close button does
/// first; the window stays when it answers no.
pub fn titled(
    title: impl Into<SharedString>,
    leave: impl Fn(&mut Window, &mut App) -> bool + 'static,
    content: impl IntoElement,
    window: &Window,
) -> Div {
    let bar = wanted(window).then(|| {
        TitleBar::new()
            .bg(rgb(style::RAIL))
            .border_color(rgb(style::BORDER))
            .text_color(rgb(style::TITLE))
            .on_close_window(move |_, window, cx| {
                if leave(window, cx) {
                    window.remove_window();
                }
            })
            .child(div().sans().text_size(fs(13.)).font_weight(style::SEMIBOLD).truncate().child(readable(title)))
    });
    div().size_full().flex().flex_col().children(bar).child(div().flex_1().min_h_0().child(content))
}
