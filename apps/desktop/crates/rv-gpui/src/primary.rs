//! The other clipboard of Linux: what is selected is in it, and a middle click
//! pastes it.

use std::cell::RefCell;

use gpui_kit::component::WindowExt;
use gpui_kit::component::input::TextareaState;
use gpui_kit::*;

use crate::chat::ChatPage;

thread_local! {
    static GIVEN: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Once, and not again when another app has selected something since.
fn give(text: String, cx: &mut App) {
    if !text.is_empty() && GIVEN.with(|given| *given.borrow() != text) {
        GIVEN.set(text.clone());
        cx.write_to_primary(ClipboardItem::new_string(text));
    }
}

/// What the mouse has just selected, in the messages or in the field of one.
/// Never a one-line field, which can be a password.
pub fn follow(chat: Entity<ChatPage>) -> impl IntoElement {
    let ended = move |event: &MouseUpEvent, phase: DispatchPhase, window: &mut Window, cx: &mut App| {
        if !phase.capture() || event.button != MouseButton::Left {
            return;
        }
        let chat = chat.clone();
        window.defer(cx, move |window, cx| {
            let field = window.focused_input(cx).and_then(|input| input.as_textarea().cloned());
            let field = field.map(|field| field.read(cx).selected_value());
            match field.filter(|text| !text.is_empty()) {
                Some(text) => give(text.into(), cx),
                None => give(chat.read(cx).selection_text(cx).unwrap_or_default(), cx),
            }
        });
    };
    canvas(|_, _, _| (), move |_, (), window, _| window.on_mouse_event(ended)).absolute().size_0()
}

/// A middle click in a field: the caret goes there, as with the first button,
/// and the text comes after it.
pub fn paste(field: Entity<TextareaState>, event: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    let Some(text) = cx.read_from_primary().and_then(|item| item.text()) else { return };
    let (position, modifiers) = (event.position, event.modifiers);
    window.defer(cx, move |window, cx| {
        let button = MouseButton::Left;
        let down = MouseDownEvent { button, position, modifiers, click_count: 1, ..Default::default() };
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
        let up = MouseUpEvent { button, position, modifiers, click_count: 1 };
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
        field.update(cx, |field, cx| field.insert(text, window, cx));
    });
}
