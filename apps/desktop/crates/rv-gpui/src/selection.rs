//! Selecting text across messages: GPUI gives each text its own layout, so
//! the range over several of them is kept here, by message and place in it.
//! It outlives the rows it covers, which leave the screen and come back.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{Bounds, Pixels, Point, SharedString, TextLayout};

use crate::rich::Rich;

/// A text of a message: the message's id and the text's rank in it.
pub type Part = (SharedString, usize);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Caret {
    part: Part,
    at: usize,
}

struct Placed {
    rich: Rc<Rich>,
    layout: TextLayout,
}

#[derive(Default)]
pub struct Selection {
    /// The texts on screen, as last drawn.
    placed: RefCell<HashMap<Part, Placed>>,
    /// The texts each message showed last, for a copy running past the screen.
    texts: RefCell<HashMap<SharedString, Vec<Rc<Rich>>>>,
    order: RefCell<HashMap<SharedString, usize>>,
    anchor: RefCell<Option<Caret>>,
    head: RefCell<Option<Caret>>,
    dragging: Cell<bool>,
}

/// Where a caret stands: its message, its text in it, its byte in the text.
type Rank = (usize, usize, usize);

impl Selection {
    /// The messages in reading order.
    pub fn set_order<'a>(&self, ids: impl Iterator<Item = &'a str>) {
        let order: HashMap<SharedString, usize> =
            ids.enumerate().map(|(at, id)| (SharedString::from(id.to_owned()), at)).collect();
        self.texts.borrow_mut().retain(|id, _| order.contains_key(id));
        self.order.replace(order);
    }

    pub fn begin_frame(&self) {
        self.placed.borrow_mut().clear();
    }

    pub fn set_texts(&self, id: &SharedString, texts: Vec<Rc<Rich>>) {
        self.texts.borrow_mut().insert(id.clone(), texts);
    }

    pub fn place(&self, part: Part, rich: Rc<Rich>, layout: TextLayout) {
        self.placed.borrow_mut().insert(part, Placed { rich, layout });
    }

    pub fn clear(&self) -> bool {
        self.dragging.set(false);
        self.anchor.replace(None);
        self.head.replace(None).is_some()
    }

    /// The text right under `at`, and the byte there.
    pub fn hit(&self, at: Point<Pixels>) -> Option<(Rc<Rich>, usize)> {
        let placed = self.placed.borrow();
        placed.values().find_map(|text| {
            let index = text.layout.bounds().contains(&at).then(|| text.layout.index_for_position(at).ok())??;
            Some((text.rich.clone(), index))
        })
    }

    /// Whether `at` falls on a text, or beside it on its lines.
    pub fn over_text(&self, at: Point<Pixels>) -> bool {
        self.placed.borrow().values().any(|text| text.layout.bounds().contains(&at))
    }

    /// The button went down: on a text a selection starts there (a word on a
    /// double click, the whole text on a triple one).
    pub fn press(&self, at: Point<Pixels>, clicks: usize) {
        self.clear();
        let placed = self.placed.borrow();
        let Some((part, text)) = placed.iter().find(|(_, text)| text.layout.bounds().contains(&at)) else { return };
        let index = match text.layout.index_for_position(at) {
            Ok(index) | Err(index) => index,
        };
        let words = &text.rich.text;
        let range = match clicks {
            1 => index..index,
            2 => word(words, index),
            _ => 0..words.len(),
        };
        self.anchor.replace(Some(Caret { part: part.clone(), at: range.start }));
        self.head.replace(Some(Caret { part: part.clone(), at: range.end }));
        self.dragging.set(clicks == 1);
    }

    /// The pointer moved with the button down; true when the selection changed.
    pub fn drag(&self, at: Point<Pixels>) -> bool {
        if !self.dragging.get() {
            return false;
        }
        let head = self.nearest(at);
        let moved = head.is_some() && head != *self.head.borrow();
        if moved {
            self.head.replace(head);
        }
        moved
    }

    pub fn release(&self) {
        self.dragging.set(false);
    }

    pub fn dragging(&self) -> bool {
        self.dragging.get()
    }

    fn nearest(&self, at: Point<Pixels>) -> Option<Caret> {
        let placed = self.placed.borrow();
        let away = |bounds: Bounds<Pixels>| {
            let down = (bounds.top() - at.y).max(at.y - bounds.bottom()).max(Pixels::ZERO);
            let across = (bounds.left() - at.x).max(at.x - bounds.right()).max(Pixels::ZERO);
            (f32::from(down), f32::from(across))
        };
        let (part, text) = placed.iter().min_by(|a, b| {
            away(a.1.layout.bounds()).partial_cmp(&away(b.1.layout.bounds())).unwrap_or(std::cmp::Ordering::Equal)
        })?;
        let index = match text.layout.index_for_position(at) {
            Ok(index) | Err(index) => index,
        };
        Some(Caret { part: part.clone(), at: index })
    }

    fn rank(&self, caret: &Caret) -> Option<Rank> {
        Some((*self.order.borrow().get(&caret.part.0)?, caret.part.1, caret.at))
    }

    fn ends(&self) -> Option<(Rank, Rank)> {
        let (anchor, head) = (self.anchor.borrow(), self.head.borrow());
        let (a, b) = (self.rank(anchor.as_ref()?)?, self.rank(head.as_ref()?)?);
        (a != b).then(|| if a < b { (a, b) } else { (b, a) })
    }

    pub fn is_empty(&self) -> bool {
        self.ends().is_none()
    }

    fn covered(
        ends: ((usize, usize, usize), (usize, usize, usize)),
        row: usize,
        part: usize,
        len: usize,
    ) -> Range<usize> {
        let (from, to) = ends;
        if (row, part) < (from.0, from.1) || (row, part) > (to.0, to.1) {
            return 0..0;
        }
        let start = if (row, part) == (from.0, from.1) { from.2 } else { 0 };
        let end = if (row, part) == (to.0, to.1) { to.2 } else { len };
        start.min(len)..end.min(len)
    }

    /// The bytes of a text the selection covers.
    pub fn within(&self, part: &Part, rich: &Rich) -> Option<Range<usize>> {
        let ends = self.ends()?;
        let row = *self.order.borrow().get(&part.0)?;
        let range = Self::covered(ends, row, part.1, rich.text.len());
        (range.start < range.end && rich.text.is_char_boundary(range.start) && rich.text.is_char_boundary(range.end))
            .then_some(range)
    }

    /// What is selected, one line per text; None when there is nothing.
    /// `unseen` gives the texts of a message never drawn.
    pub fn text(&self, unseen: impl Fn(&str) -> Vec<Rc<Rich>>) -> Option<String> {
        let ends = self.ends()?;
        let order = self.order.borrow();
        let texts = self.texts.borrow();
        let mut ids: Vec<(usize, &SharedString)> =
            order.iter().filter(|(_, at)| (ends.0.0..=ends.1.0).contains(*at)).map(|(id, at)| (*at, id)).collect();
        ids.sort_unstable();
        let mut lines = Vec::new();
        for (row, id) in ids {
            let parts = texts.get(id).cloned().unwrap_or_else(|| unseen(id));
            for (part, rich) in parts.iter().enumerate() {
                let range = Self::covered(ends, row, part, rich.text.len());
                if range.start < range.end {
                    lines.push(rich.copied(range));
                }
            }
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

/// The word around byte `at`, or the run of other characters there.
fn word(text: &str, at: usize) -> Range<usize> {
    let kind = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    let at = (0..=at.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    let Some(here) = text[at..].chars().next().or_else(|| text[..at].chars().next_back()).map(kind) else {
        return 0..0;
    };
    let start = text[..at].char_indices().rev().take_while(|(_, c)| kind(*c) == here).last().map_or(at, |(i, _)| i);
    let end = text[at..].char_indices().find(|(_, c)| kind(*c) != here).map_or(text.len(), |(i, _)| at + i);
    start..end
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn over(selection: &Selection, from: (&str, usize, usize), to: (&str, usize, usize)) {
        let caret = |(id, part, at): (&str, usize, usize)| Caret { part: (id.to_owned().into(), part), at };
        selection.anchor.replace(Some(caret(from)));
        selection.head.replace(Some(caret(to)));
    }

    #[test]
    fn a_selection_runs_across_messages_in_reading_order_either_way() {
        let selection = Selection::default();
        selection.set_order(["a", "b", "c"].into_iter());
        let rich = |text: &str| Rc::new(Rich::plain(text));
        selection.set_texts(&"a".into(), vec![rich("first line"), rich("second")]);
        selection.set_texts(&"c".into(), vec![rich("the end")]);
        let unseen = |id: &str| vec![Rc::new(Rich::plain(format!("unseen {id}")))];
        over(&selection, ("a", 0, 6), ("c", 0, 3));
        assert_eq!(selection.text(unseen).unwrap(), "line\nsecond\nunseen b\nthe");
        over(&selection, ("c", 0, 3), ("a", 0, 6));
        assert_eq!(selection.text(unseen).unwrap(), "line\nsecond\nunseen b\nthe");
        assert_eq!(selection.within(&("a".into(), 0), &Rich::plain("first line")), Some(6..10));
        over(&selection, ("a", 0, 6), ("a", 0, 6));
        assert!(selection.is_empty());
        assert!(selection.text(unseen).is_none());
    }

    #[test]
    fn rows_coming_before_do_not_move_the_selection() {
        let selection = Selection::default();
        selection.set_order(["b", "c"].into_iter());
        selection.set_texts(&"b".into(), vec![Rc::new(Rich::plain("hello"))]);
        over(&selection, ("b", 0, 0), ("b", 0, 5));
        selection.set_order(["a", "b", "c"].into_iter());
        assert_eq!(selection.text(|_| Vec::new()).unwrap(), "hello");
    }

    #[test]
    fn a_double_click_takes_the_word() {
        assert_eq!(word("say héllo, you", 6), 4..10);
        assert_eq!(word("say", 3), 0..3);
        assert_eq!(word("", 0), 0..0);
    }
}
