//! Markdown as it is typed: the bar under a field, its shortcuts, how the
//! draft looks, and the words the dictionaries do not know.

use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{SpellChecker, TextDecoration, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::compose::{self, Edited, LineKind, Style};
use rv_desktop::i18n::t;
use rv_desktop::spell;

use crate::assets::icon;
use crate::style::{self, fs, readable};
use crate::ui::Pressable;
use crate::ui::tip;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Wrap(&'static str),
    Lines(LineKind),
    CodeBlock,
    Link,
}

/// Which text a formatting bar writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marks {
    /// A message: the servers' own `*bold*` and `~strike~`.
    Message,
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

/// Puts an edit in the field, which can undo it.
pub fn put(field: &mut TextareaState, edited: &Edited, window: &mut Window, cx: &mut Context<TextareaState>) {
    let range = byte_at(&edited.text, edited.start)..byte_at(&edited.text, edited.end);
    field.replace_all(edited.text.clone(), window, cx);
    field.set_selected_range(range, cx);
}

/// Applies a format to the selection (or at the cursor) and keeps it selected.
pub fn apply(field: &Entity<TextareaState>, format: Format, window: &mut Window, cx: &mut App) {
    field.update(cx, |field, cx| {
        let text = field.value().to_string();
        let range = field.selected_range();
        let (start, end) = (char_at(&text, range.start), char_at(&text, range.end));
        let edited = match format {
            Format::Wrap(marker) => compose::toggle_wrap(&text, start, end, marker),
            Format::Lines(kind) => compose::toggle_lines(&text, start, end, kind),
            Format::CodeBlock => compose::code_block(&text, start, end),
            Format::Link => compose::link(&text, start, end),
        };
        put(field, &edited, window, cx);
        field.focus(window, cx);
    });
}

/// Shift+Enter in a list: the next item's marker comes with the new line.
/// False when there is none to continue.
pub fn continue_list(field: &Entity<TextareaState>, window: &mut Window, cx: &mut App) -> bool {
    field.update(cx, |field, cx| {
        if !field.selected_range().is_empty() {
            return false;
        }
        let text = field.value().to_string();
        let Some(edited) = compose::list_break(&text, char_at(&text, field.cursor())) else { return false };
        put(field, &Edited { end: edited.start, ..edited }, window, cx);
        true
    })
}

/// What a key press formats in a message. Some keyboards name a digit key by
/// what it types with Shift.
pub fn shortcut(stroke: &Keystroke, cx: &App) -> Option<Format> {
    let held = stroke.modifiers;
    if !held.secondary(cx) || held.alt {
        return None;
    }
    match (stroke.key.as_str(), held.shift) {
        ("b", _) => Some(Format::Wrap("*")),
        ("i", _) => Some(Format::Wrap("_")),
        ("x", true) => Some(Format::Wrap("~")),
        // Without Shift it opens the room switcher.
        ("k", true) => Some(Format::Link),
        ("e", true) => Some(Format::CodeBlock),
        ("e", false) => Some(Format::Wrap("`")),
        ("7" | "&", true) => Some(Format::Lines(LineKind::Numbered)),
        ("8" | "*", true) => Some(Format::Lines(LineKind::Bullet)),
        ("9" | "(", true) => Some(Format::Lines(LineKind::Quote)),
        _ => None,
    }
}

fn restyled(mut look: HighlightStyle, style: Style) -> HighlightStyle {
    let color = |value: u32| Some(Hsla::from(rgb(value)));
    match style {
        Style::Bold | Style::Heading => look.font_weight = Some(style::BLACK),
        Style::Italic => look.font_style = Some(FontStyle::Italic),
        Style::Strike => look.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: None }),
        Style::Code | Style::CodeBlock => look.background_color = color(style::BORDER),
        Style::Quote => {
            look.color = color(style::NAME);
            look.font_style = Some(FontStyle::Italic);
        }
        Style::Marker => look.color = color(style::DIM),
    }
    look
}

/// How the draft looks, one decoration per run of text: they never overlap.
fn decorations(text: &str) -> Vec<TextDecoration> {
    let spans = compose::spans(text);
    let mut cuts: Vec<usize> = spans.iter().flat_map(|span| [span.start, span.end]).collect();
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .filter_map(|cut| {
            let over: Vec<_> = spans.iter().filter(|span| span.start <= cut[0] && span.end >= cut[1]).collect();
            if over.is_empty() {
                return None;
            }
            let look = over.iter().fold(HighlightStyle::default(), |look, span| restyled(look, span.style));
            Some(TextDecoration::new(byte_at(text, cut[0])..byte_at(text, cut[1]), look))
        })
        .collect()
}

/// Draws the field's text as its Markdown reads; called on each edit.
pub fn restyle(field: &Entity<TextareaState>, cx: &mut App) {
    field.update(cx, |field, cx| {
        let decorations = decorations(&field.value());
        field.set_decorations(decorations, cx);
    });
}

/// The user's dictionaries, for a field: unknown words are underlined, a right
/// click on one offers corrections.
pub struct Dictionary;

impl SpellChecker for Dictionary {
    fn misspelled_words(&self, text: &str, _: &App) -> Vec<Range<usize>> {
        compose::words(text)
            .into_iter()
            .map(|(start, end)| byte_at(text, start)..byte_at(text, end))
            .filter(|range| !spell::check(&text[range.clone()]))
            .collect()
    }

    fn guesses(&self, word: &str, _: &App) -> Vec<SharedString> {
        spell::suggest(word).into_iter().map(SharedString::from).collect()
    }

    fn learn(&self, word: &str, cx: &mut App) {
        spell::learn(word);
        cx.refresh_windows();
    }
}

enum Face {
    Icon(IconName),
    Text(&'static str),
}

/// The bar of formats under a field.
pub fn toolbar(field: &Entity<TextareaState>, marks: Marks) -> impl IntoElement {
    let (bold, strike) = if marks == Marks::Message { ("*", "~") } else { ("**", "~~") };
    let items = [
        ("format.bold", Face::Icon(IconName::Bold), Format::Wrap(bold)),
        ("format.italic", Face::Icon(IconName::Italic), Format::Wrap("_")),
        ("format.strike", Face::Icon(IconName::Strikethrough), Format::Wrap(strike)),
        ("format.heading", Face::Text("H"), Format::Lines(LineKind::Heading)),
        ("format.link", Face::Icon(IconName::Link), Format::Link),
        ("format.code", Face::Icon(IconName::CodeXml), Format::Wrap("`")),
        ("format.code_block", Face::Icon(IconName::Braces), Format::CodeBlock),
        ("format.quote", Face::Icon(IconName::Quote), Format::Lines(LineKind::Quote)),
        ("format.bullets", Face::Icon(IconName::List), Format::Lines(LineKind::Bullet)),
        ("format.numbers", Face::Icon(IconName::ListOrdered), Format::Lines(LineKind::Numbered)),
    ];
    let mut bar = div().id("format-bar").flex().items_center().gap(px(2.)).mx(px(6.)).overflow_x_scroll();
    for (at, (key, face, format)) in items.into_iter().enumerate() {
        if at == 3 || at == 7 {
            bar = bar.child(div().flex_none().w(px(1.)).h(px(16.)).mx(px(5.)).bg(rgb(style::BORDER)));
        }
        let field = field.clone();
        bar = bar.child(
            div()
                .id(key)
                .pressable(Role::Button)
                .aria_label(t(key))
                .flex_none()
                .w(px(38.))
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_size(fs(14.))
                .font_weight(style::SEMIBOLD)
                .text_color(rgb(style::MUTED))
                .hover(|button| button.bg(rgb(style::RAISED)).text_color(rgb(style::TITLE)))
                .cursor_pointer()
                .tooltip(tip(t(key)))
                // The field keeps its focus and selection.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |_, window, cx| apply(&field, format, window, cx))
                .map(|button| match face {
                    Face::Icon(name) => button.child(icon(name).size(px(16.))),
                    Face::Text(text) => button.child(readable(text)),
                }),
        );
    }
    bar
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn offsets_go_both_ways_past_accents_and_emoji() {
        let text = "é😀b";
        assert_eq!((byte_at(text, 0), byte_at(text, 1), byte_at(text, 2), byte_at(text, 9)), (0, 2, 6, 7));
        assert_eq!((char_at(text, 0), char_at(text, 2), char_at(text, 6), char_at(text, 7)), (0, 1, 2, 3));
    }

    #[test]
    fn a_draft_is_drawn_in_runs_that_never_overlap() {
        let text = "é *gras _les deux_* fin";
        let runs = decorations(text);
        assert!(runs.windows(2).all(|pair| pair[0].range.end <= pair[1].range.start));
        let at = |word: &str| {
            let byte = text.find(word).unwrap();
            runs.iter().find(|run| run.range.contains(&byte)).map(|run| run.style)
        };
        assert_eq!(at("gras").unwrap().font_weight, Some(style::BLACK));
        assert_eq!(at("*").unwrap().color, Some(rgb(style::DIM).into()));
        assert!(at("fin").is_none());
    }

    #[test]
    fn plain_text_has_no_run() {
        assert!(decorations("rien de special").is_empty());
    }
}
