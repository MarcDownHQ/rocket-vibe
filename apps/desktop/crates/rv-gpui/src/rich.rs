//! A message's markdown as texts ready to lay out: each one its words, the
//! styles over them, its links and its server emoji.

use std::ops::Range;
use std::rc::Rc;

use rv_core::markdown::{Align, Block};
use rv_core::runs::Run;

use crate::style;

/// Room left in the text for a server emoji, drawn over it: an em space and a third.
const EMOJI_ROOM: &str = "\u{2003}\u{2004}";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rich {
    pub text: String,
    pub runs: Vec<(Range<usize>, Run)>,
    pub links: Vec<(Range<usize>, String)>,
    /// Server emoji, by shortcode, and the room each one has in the text.
    pub emoji: Vec<(Range<usize>, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Text(Rc<Rich>),
    Heading(u8, Rc<Rich>),
    Quote(Vec<Body>),
    Code(Rc<Rich>),
    List(Vec<(String, Rc<Rich>)>),
    BigEmoji(Rc<Rich>),
    Table { header: Vec<Rc<Rich>>, rows: Vec<Vec<Rc<Rich>>>, align: Vec<Align> },
    Gap,
}

impl Rich {
    pub fn plain(text: impl Into<String>) -> Self {
        Rich { text: text.into(), ..Rich::default() }
    }

    /// `known`: whether the server has an emoji by that shortcode.
    fn of(markup: &str, mut known: impl FnMut(&str) -> bool) -> Self {
        let mut out = Rich::default();
        for mut run in rv_core::runs::runs(markup) {
            let start = out.text.len();
            let emoji = run.custom_emoji.take().filter(|code| known(code));
            match &emoji {
                Some(_) => out.text.push_str(EMOJI_ROOM),
                None => out.text.push_str(&run.text),
            }
            let range = start..out.text.len();
            if let Some(code) = emoji {
                out.emoji.push((range.clone(), code));
            }
            if let Some(link) = &run.link {
                match out.links.last_mut() {
                    Some((last, href)) if last.end == range.start && href == link => last.end = range.end,
                    _ => out.links.push((range.clone(), link.clone())),
                }
            }
            run.text = String::new();
            if run != Run::default() {
                out.runs.push((range, run));
            }
        }
        out
    }

    /// `range` of the text as it is copied: a server emoji by its code.
    pub fn copied(&self, range: Range<usize>) -> String {
        let mut out = String::new();
        let mut at = range.start;
        for (room, code) in &self.emoji {
            if room.end <= at || room.start >= range.end {
                continue;
            }
            if room.start > at {
                out.push_str(&self.text[at..room.start]);
            }
            out.push_str(&format!(":{code}:"));
            at = room.end;
        }
        if at < range.end {
            out.push_str(&self.text[at..range.end]);
        }
        out
    }

    pub fn link_at(&self, index: usize) -> Option<&str> {
        self.links.iter().find(|(range, _)| range.contains(&index)).map(|(_, link)| link.as_str())
    }

    pub fn emoji_at(&self, index: usize) -> Option<&str> {
        self.emoji.iter().find(|(range, _)| range.contains(&index)).map(|(_, code)| code.as_str())
    }
}

/// A run's text colour, None for the one of its text.
pub fn ink(run: &Run) -> Option<u32> {
    let channel = run.link.as_deref().is_some_and(|link| link.starts_with("rv-room:"));
    match (run.mention, run.link.is_some()) {
        (true, _) if channel => Some(style::VIOLET),
        (true, _) => Some(0xFF7AB4),
        (false, true) => Some(style::LINK),
        _ => None,
    }
}

pub fn ground(run: &Run) -> Option<u32> {
    if run.highlight {
        Some(0x4A2140)
    } else if run.code {
        Some(style::RAISED)
    } else {
        None
    }
}

pub fn bodies(blocks: &[Block], known: &dyn Fn(&str) -> bool) -> Vec<Body> {
    let rich = |markup: &str| Rc::new(Rich::of(markup, known));
    blocks
        .iter()
        .map(|block| match block {
            Block::Paragraph(markup) => Body::Text(rich(markup)),
            Block::Heading { level, markup } => Body::Heading(*level, rich(markup)),
            Block::Quote(inner) => Body::Quote(bodies(inner, known)),
            Block::Code(code) => Body::Code(Rc::new(Rich::plain(code.clone()))),
            Block::List(items) => Body::List(items.iter().map(|(mark, text)| (mark.clone(), rich(text))).collect()),
            Block::BigEmoji(glyphs) => {
                let mut resolved = true;
                let content = Rc::new(Rich::of(glyphs, |code| {
                    let found = known(code);
                    resolved &= found;
                    found
                }));
                if resolved { Body::BigEmoji(content) } else { Body::Text(content) }
            }
            Block::Table { header, rows, align } => Body::Table {
                header: header.iter().map(|cell| rich(cell)).collect(),
                rows: rows.iter().map(|row| row.iter().map(|cell| rich(cell)).collect()).collect(),
                align: align.clone(),
            },
            Block::Break => Body::Gap,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn text(source: &str) -> Rc<Rich> {
        let context = rv_core::markdown::Context { me: "maya", names: None };
        let blocks = rv_core::markdown::render(None, Some(source), &context);
        match &bodies(&blocks, &|code| code == "party_blob")[0] {
            Body::Text(rich) => rich.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn only_fully_resolved_emoji_are_enlarged() {
        let context = rv_core::markdown::Context { me: "maya", names: None };
        let render = |source| {
            let blocks = rv_core::markdown::render(None, Some(source), &context);
            bodies(&blocks, &|code| code == "party_blob")
        };
        assert!(matches!(render(":smile:").as_slice(), [Body::BigEmoji(_)]));
        assert!(matches!(render(":party_blob:").as_slice(), [Body::BigEmoji(_)]));
        assert_eq!(text(":unknown_blob:").text, ":unknown_blob:");
        let mixed = text(":party_blob: :unknown_blob:");
        assert_eq!(mixed.emoji.len(), 1);
        assert!(mixed.text.ends_with(":unknown_blob:"));
    }

    #[test]
    fn runs_and_links_cover_their_words() {
        let rich = text("hey *bold* and `code` see https://x.y/a?b=1&c=2");
        assert_eq!(rich.text, "hey bold and code see https://x.y/a?b=1&c=2");
        let styled =
            |word: &str| rich.runs.iter().find(|(range, _)| &rich.text[range.clone()] == word).unwrap().1.clone();
        assert!(styled("bold").bold);
        assert!(styled("code").code);
        let at = rich.text.find("x.y").unwrap();
        assert_eq!(rich.link_at(at), Some("https://x.y/a?b=1&c=2"));
        assert_eq!(rich.link_at(0), None);
    }

    #[test]
    fn a_server_emoji_leaves_room_and_copies_as_its_code() {
        let rich = text("so :party_blob: good");
        assert_eq!(rich.emoji.len(), 1);
        assert_eq!(rich.copied(0..rich.text.len()), "so :party_blob: good");
        assert_eq!(rich.copied(0..2), "so");
        let unknown = text("so :nowhere_blob: good");
        assert!(unknown.emoji.is_empty());
        assert_eq!(unknown.text, "so :nowhere_blob: good");
    }
}
