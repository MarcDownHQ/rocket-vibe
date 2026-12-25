//! What a message carries beside its text, as cards: quoted messages, files,
//! audio and video, link previews, video links, X posts and calls.

use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::store::MessageRow;

use crate::rows::RowCx;

/// What a message's attachments and links say, read once per version of its row.
#[derive(Default)]
pub struct Parsed {}

impl Parsed {
    pub fn of(_row: &MessageRow, _chat: Option<&Chat>) -> Self {
        Parsed::default()
    }

    /// The text is already in a card: a GIF's, a poll's, a form step's title.
    pub fn replaces_text(&self) -> bool {
        false
    }
}

/// The messages it quotes.
pub fn above(_: &MessageRow, _: &Parsed, _: &RowCx, _: &mut Window, _: &mut App) -> Vec<AnyElement> {
    Vec::new()
}

/// Everything else, under its text.
pub fn below(_: &MessageRow, _: &Parsed, _: &RowCx, _: &mut Window, _: &mut App) -> Vec<AnyElement> {
    Vec::new()
}

pub fn discussion(_: &MessageRow, _rid: &str, _: &RowCx, _: &mut Window, _: &mut App) -> AnyElement {
    div().into_any_element()
}
