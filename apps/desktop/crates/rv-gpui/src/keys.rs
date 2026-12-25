//! The shortcuts of the whole window, taken before any field sees the key.

use gpui_kit::component::WindowExt;
use gpui_kit::*;

use crate::style;
use crate::window::{AppWindow, Page};

/// What an AZERTY keyboard types on the digit keys without Shift, 1 to 0.
const AZERTY: [&str; 10] = ["&", "é", "\"", "'", "(", "-", "è", "_", "ç", "à"];

/// The digit a Ctrl + key press means: the key's own symbol, or the one the
/// same key types with Shift on an AZERTY keyboard.
fn digit(key: &str) -> Option<u32> {
    let mut letters = key.chars();
    let own = letters.next().and_then(|c| c.to_digit(10)).filter(|_| letters.next().is_none());
    own.or_else(|| AZERTY.iter().position(|symbol| *symbol == key).map(|at| (at as u32 + 1) % 10))
}

/// What a Ctrl + key press does to the zoom: larger (`Some(Some(true))`) with
/// + or =, smaller with -, back to 100 % with 0.
fn zoom(key: &str) -> Option<Option<bool>> {
    match key {
        "+" | "=" | "add" => Some(Some(true)),
        "-" | "_" | "subtract" => Some(Some(false)),
        _ if digit(key) == Some(0) => Some(None),
        _ => None,
    }
}

pub fn install(app: WeakEntity<AppWindow>, handle: AnyWindowHandle, cx: &mut App) {
    cx.intercept_keystrokes(move |event, window, cx| {
        if window.window_handle() != handle {
            return;
        }
        let taken = app.update(cx, |app, cx| app.shortcut(&event.keystroke, window, cx)).unwrap_or(false);
        if taken {
            cx.stop_propagation();
        }
    })
    .detach();
}

/// Whether the focus is in a text field holding text: Shift+arrows select
/// there, so they do not move between rooms.
fn editing_text(window: &mut Window, cx: &mut App) -> bool {
    window.has_focused_input(cx) && window.focused_input(cx).is_some_and(|input| !input.value(cx).is_empty())
}

impl AppWindow {
    fn shortcut(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (held, key) = (stroke.modifiers, stroke.key.as_str());
        let only = |modifiers: Modifiers| held == modifiers;
        let command = Modifiers::secondary_key(cx);
        if held.secondary(cx)
            && !held.alt
            && (cfg!(target_os = "macos") || !held.platform)
            && let Some(zoom) = zoom(key)
        {
            style::zoom(zoom, cx);
            return true;
        }
        // Not on the sign-in page nor under a dialog.
        if self.page != Page::Chat || window.has_active_dialog(cx) {
            return false;
        }
        let shifted = Modifiers { shift: true, ..command };
        let shift = Modifiers { shift: true, ..Default::default() };
        let alt = Modifiers { alt: true, ..Default::default() };
        let chat = self.chat.clone();
        if only(command) && key == "c" {
            return chat.update(cx, |chat, cx| chat.copy_selection(cx));
        }
        // Before a text field takes it for "unselect all".
        if only(shifted) && key == "a" {
            self.open_activity(window, cx);
            return true;
        }
        if only(shifted) && key == "f" {
            chat.update(cx, |chat, cx| chat.open_local_search(window, cx));
            return true;
        }
        if only(command) && key == "k" {
            chat.update(cx, |chat, cx| chat.open_switcher(window, cx));
            return true;
        }
        if only(alt) && matches!(key, "left" | "right") {
            chat.update(cx, |chat, cx| match key {
                "left" => chat.navigate_back(window, cx),
                _ => chat.navigate_forward(window, cx),
            });
            return true;
        }
        if only(shift) && matches!(key, "up" | "down") && !editing_text(window, cx) {
            chat.update(cx, |chat, cx| chat.step_room(key == "down", window, cx));
            return true;
        }
        if only(command)
            && let Some(slot) = digit(key).and_then(rv_core::server_rail::shortcut_slot)
        {
            self.rail.update(cx, |rail, cx| rail.open_slot(slot, cx));
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{digit, zoom};

    #[test]
    fn a_digit_is_read_on_both_keyboards() {
        assert_eq!(digit("1"), Some(1));
        assert_eq!(digit("&"), Some(1));
        assert_eq!(digit("à"), Some(0));
        assert_eq!(digit("k"), None);
        assert_eq!(digit("f1"), None);
    }

    #[test]
    fn zoom_keys() {
        assert_eq!(zoom("="), Some(Some(true)));
        assert_eq!(zoom("-"), Some(Some(false)));
        assert_eq!(zoom("0"), Some(None));
        assert_eq!(zoom("1"), None);
    }
}
