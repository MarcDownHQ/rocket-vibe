//! Markdown as it is typed.

use gpui_kit::component::input::TextareaState;
use gpui_kit::*;

/// Which text a formatting bar writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marks {
    /// A notes document: standard markdown, which every notes provider reads.
    Notes,
}

/// `rv_core::compose` counts characters, the field counts bytes.
pub fn char_at(text: &str, byte: usize) -> usize {
    text.char_indices().take_while(|(at, _)| *at < byte).count()
}

pub fn byte_at(text: &str, char: usize) -> usize {
    text.char_indices().nth(char).map_or(text.len(), |(at, _)| at)
}

/// The bar of formats under a field.
pub fn toolbar(_: &Entity<TextareaState>, _: Marks) -> impl IntoElement {
    div()
}
