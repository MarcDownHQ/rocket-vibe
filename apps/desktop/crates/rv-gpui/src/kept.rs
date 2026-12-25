//! What was typed in a form and not sent. However the form closes, it comes
//! back filled; once sent, `forget` drops it. Never for a password, a code or
//! an API key.

use std::collections::HashMap;

use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::*;

#[derive(Default)]
struct Kept(HashMap<String, SharedString>);

impl Global for Kept {}

pub trait Field: EventEmitter<InputEvent> + Sized + 'static {
    fn typed(&self) -> SharedString;
    fn fill(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>);
}

impl Field for InputState {
    fn typed(&self) -> SharedString {
        self.value()
    }

    fn fill(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.set_value(text, window, cx);
    }
}

impl Field for TextareaState {
    fn typed(&self) -> SharedString {
        self.value()
    }

    fn fill(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.set_value(text, window, cx);
    }
}

fn key(form: &str, field: &str) -> String {
    format!("{form}\n{field}")
}

/// Fills `input` with what was typed in this field of `form` last time, and
/// remembers what is typed from now on. `form` names the form and what it is
/// about: a room, a message, an account.
pub fn keep<F: Field>(form: &str, field: &str, input: &Entity<F>, window: &mut Window, cx: &mut App) {
    let key = key(form, field);
    let before = input.read(cx).typed();
    if let Some(text) = cx.default_global::<Kept>().0.get(&key).cloned() {
        input.update(cx, |input, cx| input.fill(text, window, cx));
    }
    cx.subscribe(input, move |input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            let text = input.read(cx).typed();
            let kept = &mut cx.default_global::<Kept>().0;
            if text == before {
                kept.remove(&key);
            } else {
                kept.insert(key.clone(), text);
            }
        }
    })
    .detach();
}

/// The form went through.
pub fn forget(form: &str, cx: &mut App) {
    let form = key(form, "");
    cx.default_global::<Kept>().0.retain(|key, _| !key.starts_with(&form));
}
