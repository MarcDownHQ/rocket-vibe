//! The shortcuts of the whole window, taken before any field sees the key.

use gpui_kit::component::WindowExt;
use gpui_kit::*;

use crate::style;
use crate::window::{AppWindow, Page};

/// What the digit keys type without Shift, 1 to 0, on the layouts where digits
/// need it, by words of the layout's name. The first match counts; a layout of
/// no line types its digits directly.
const DIGIT_KEYS: [(&[&str], &[&str]); 8] = [
    (&["canad", "swi", "suisse", "dvorak", "ergo", "(us)"], &[]),
    (&["bepo", "bépo"], &["\"«»()@+-/*"]),
    (&["afnor", "0001040c"], &["àéèê()‘’«»"]),
    (&["belg"], &[MAC_FRENCH]),
    (&["fren", "fran", "azerty", "breton", "occitan"], &["&é\"'(-è_çà", MAC_FRENCH]),
    (&["czech"], &["+ěščřžýáíé"]),
    (&["slovak"], &["+ľščťžýáíé"]),
    (&["lithuanian"], &["ąčęėįšųū90", "ąčęėįšųū„“"]),
];

const MAC_FRENCH: &str = "&é\"'(§è!çà";

/// Linux names the keys outside ASCII instead of giving what they type.
const NAMED_KEYS: [(&str, char); 30] = [
    ("aacute", 'á'),
    ("agrave", 'à'),
    ("aogonek", 'ą'),
    ("ccaron", 'č'),
    ("ccedilla", 'ç'),
    ("doublelowquotemark", '„'),
    ("eabovedot", 'ė'),
    ("eacute", 'é'),
    ("ecaron", 'ě'),
    ("ecircumflex", 'ê'),
    ("egrave", 'è'),
    ("eogonek", 'ę'),
    ("guillemetleft", '«'),
    ("guillemetright", '»'),
    ("guillemotleft", '«'),
    ("guillemotright", '»'),
    ("iacute", 'í'),
    ("iogonek", 'į'),
    ("lcaron", 'ľ'),
    ("leftdoublequotemark", '“'),
    ("leftsinglequotemark", '‘'),
    ("rcaron", 'ř'),
    ("rightsinglequotemark", '’'),
    ("scaron", 'š'),
    ("section", '§'),
    ("tcaron", 'ť'),
    ("umacron", 'ū'),
    ("uogonek", 'ų'),
    ("yacute", 'ý'),
    ("zcaron", 'ž'),
];

/// The one character a key types, if it types one.
fn symbol(key: &str) -> Option<char> {
    let mut letters = key.chars();
    match (letters.next(), letters.next()) {
        (Some(only), None) => Some(only),
        _ => NAMED_KEYS.iter().find(|(name, _)| *name == key).map(|(_, symbol)| *symbol),
    }
}

/// The digit a Ctrl + key press means: the key's own symbol, or the one the
/// same key types with Shift on `layout`.
fn digit(key: &str, layout: &str) -> Option<u32> {
    let symbol = symbol(key)?;
    symbol.to_digit(10).or_else(|| {
        let layout = layout.to_lowercase();
        let (_, rows) = DIGIT_KEYS.iter().find(|(words, _)| words.iter().any(|word| layout.contains(word)))?;
        let at = rows.iter().find_map(|row| row.chars().position(|typed| typed == symbol))?;
        Some((at as u32 + 1) % 10)
    })
}

/// What a Ctrl + key press does to the zoom: larger (`Some(Some(true))`) with
/// + or =, smaller with -, back to 100 % with 0.
pub(crate) fn zoom(key: &str, layout: &str) -> Option<Option<bool>> {
    match key {
        "+" | "=" | "add" => Some(Some(true)),
        "-" | "_" | "subtract" => Some(Some(false)),
        _ if digit(key, layout) == Some(0) => Some(None),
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
        let layout = format!("{} {}", cx.keyboard_layout().id(), cx.keyboard_layout().name());
        if held.secondary(cx)
            && !held.alt
            && (cfg!(target_os = "macos") || !held.platform)
            && let Some(zoom) = zoom(key, &layout)
            && !crate::viewer::focused(window)
        {
            style::zoom(zoom, cx);
            return true;
        }
        // Not on the sign-in page nor under a dialog.
        if self.page != Page::Chat || window.has_active_dialog(cx) {
            return false;
        }
        if held == Modifiers::default() && key == "escape" {
            return self.chat.update(cx, |chat, cx| chat.leave_thread(window, cx));
        }
        let shifted = Modifiers { shift: true, ..command };
        let shift = Modifiers { shift: true, ..Default::default() };
        let alt = Modifiers { alt: true, ..Default::default() };
        #[cfg(target_os = "linux")]
        if only(shift) && key == "insert" {
            return self.paste_into_composer(window, cx);
        }
        if only(shifted) && key == "s" {
            crate::ui::close_popup(window, cx);
            self.hide_rail(!rv_desktop::server_rail::hidden(), cx);
            return true;
        }
        if key == "tab" && only(Modifiers { control: true, shift: held.shift, ..Default::default() }) {
            crate::ui::close_popup(window, cx);
            self.rail.update(cx, |rail, cx| rail.step(held.shift, cx));
            return true;
        }
        let chat = self.chat.clone();
        if only(command) && matches!(key, "c" | "insert") {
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
            && let Some(slot) = digit(key, &layout).and_then(rv_core::server_rail::shortcut_slot)
        {
            crate::ui::close_popup(window, cx);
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
    fn a_digit_is_read_on_every_keyboard() {
        assert_eq!(digit("1", "English (US)"), Some(1));
        assert_eq!(digit("&", "French"), Some(1));
        assert_eq!(digit("à", "French (AZERTY)"), Some(0));
        assert_eq!(digit("š", "Czech"), Some(3));
        assert_eq!(digit("é", "Czech"), Some(0));
        assert_eq!(digit("é", "French"), Some(2));
        assert_eq!(digit("(", "French (BEPO)"), Some(4));
        assert_eq!(digit("§", "com.apple.keylayout.French Français"), Some(6));
        assert_eq!(digit("!", "Belgian"), Some(8));
        assert_eq!(digit("k", "French"), None);
        assert_eq!(digit("f1", "French"), None);
    }

    #[test]
    fn a_digit_is_read_from_a_key_linux_names() {
        let typed = ["&", "eacute", "\"", "'", "(", "-", "egrave", "_", "ccedilla", "agrave"];
        let read: Vec<_> = typed.iter().map(|key| digit(key, "French")).collect();
        assert_eq!(read, [1, 2, 3, 4, 5, 6, 7, 8, 9, 0].map(Some));
        assert_eq!(digit("scaron", "Czech (QWERTY)"), Some(3));
        assert_eq!(digit("umacron", "Lithuanian"), Some(8));
        assert_eq!(zoom("agrave", "French"), Some(None));
        assert_eq!(zoom("eacute", "French"), None);
    }

    #[test]
    fn a_symbol_is_no_digit_where_digits_are_typed_directly() {
        for layout in ["English (US)", "French (Canada)", "French (Switzerland)", "French (US)", "German", ""] {
            assert_eq!(digit("'", layout), None, "{layout}");
            assert_eq!(digit("eacute", layout), None, "{layout}");
            assert_eq!(digit("4", layout), Some(4), "{layout}");
        }
    }

    #[test]
    fn zoom_keys() {
        assert_eq!(zoom("=", ""), Some(Some(true)));
        assert_eq!(zoom("-", ""), Some(Some(false)));
        assert_eq!(zoom("0", ""), Some(None));
        assert_eq!(zoom("1", ""), None);
    }
}
