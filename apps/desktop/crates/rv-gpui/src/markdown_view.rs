//! Draws a message's texts: styled, selectable, their links followed, their
//! server emoji painted in the room kept for them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::markdown::Align;
use rv_core::provider::Chat;

use crate::media;
use crate::rich::{self, Body, Rich};
use crate::selection::Selection;
use crate::style::{self, fs, readable};
use crate::widgets;

/// How a text is written.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub size: f32,
    pub line: f32,
    pub color: u32,
    pub weight: FontWeight,
    pub family: &'static str,
    /// The height of a server emoji in it.
    pub emoji: f32,
}

pub const BODY: Look =
    Look { size: 14., line: 20., color: style::TEXT, weight: style::REGULAR, family: style::SANS, emoji: 20. };

pub fn code() -> Look {
    Look { size: 13., line: 18., family: style::mono(), ..BODY }
}

fn heading(level: u8) -> Look {
    let size = match level {
        1 => 20.,
        2 => 18.,
        3 => 16.,
        _ => 15.,
    };
    Look { size, line: size * 1.5, color: style::TITLE, weight: style::BOLD, family: style::DISPLAY, emoji: 20. }
}

/// Where texts are drawn: a message, whose texts are counted for the
/// selection, or anywhere else (`Texts::loose`).
pub struct Texts {
    pub id: SharedString,
    pub chat: Option<Chat>,
    pub selection: Option<Rc<Selection>>,
    drawn: RefCell<Vec<Rc<Rich>>>,
    tables: Cell<usize>,
}

impl Texts {
    pub fn new(id: SharedString, chat: Option<Chat>, selection: Rc<Selection>) -> Self {
        Texts { id, chat, selection: Some(selection), drawn: RefCell::default(), tables: Cell::default() }
    }

    /// Texts outside the message list: no selection, links still followed.
    pub fn loose(id: impl Into<SharedString>, chat: Option<Chat>) -> Self {
        Texts { id: id.into(), chat, selection: None, drawn: RefCell::default(), tables: Cell::default() }
    }

    /// Whether the account's server has an emoji by that shortcode.
    pub fn knows(chat: Option<&Chat>, code: &str) -> bool {
        emoji_path(chat, code).is_some()
    }

    /// The texts drawn so far, in order.
    pub fn drawn(&self) -> Vec<Rc<Rich>> {
        self.drawn.borrow().clone()
    }

    pub fn text(&self, rich: &Rc<Rich>, look: Look, window: &mut Window, cx: &mut App) -> AnyElement {
        let part = (self.id.clone(), self.drawn.borrow().len());
        self.drawn.borrow_mut().push(rich.clone());
        let selected = self.selection.as_ref().and_then(|selection| selection.within(&part, rich));
        let mut cuts = vec![0, rich.text.len()];
        cuts.extend(rich.runs.iter().flat_map(|(range, _)| [range.start, range.end]));
        cuts.extend(selected.iter().flat_map(|range| [range.start, range.end]));
        cuts.sort_unstable();
        cuts.dedup();
        let mut from = 0;
        let runs = cuts
            .windows(2)
            .map(|cut| {
                while rich.runs.get(from).is_some_and(|(range, _)| range.end <= cut[0]) {
                    from += 1;
                }
                let run = rich.runs.get(from).filter(|(range, _)| range.contains(&cut[0])).map(|(_, run)| run);
                let mut face = Font { weight: look.weight, ..style::face(look.family) };
                let (mut color, mut ground, mut struck) = (look.color, None, false);
                if let Some(run) = run {
                    if run.bold || run.mention {
                        face.weight = style::BLACK;
                    }
                    if run.italic {
                        face.style = FontStyle::Italic;
                    }
                    if run.code {
                        face.family = style::mono().into();
                    }
                    color = rich::ink(run).unwrap_or(color);
                    ground = rich::ground(run);
                    struck = run.strike;
                }
                if selected.as_ref().is_some_and(|range| range.contains(&cut[0])) {
                    ground = Some(style::SELECTION);
                }
                TextRun {
                    len: cut[1] - cut[0],
                    font: face,
                    color: rgb(color).into(),
                    background_color: ground.map(|ground| rgb(ground).into()),
                    underline: None,
                    strikethrough: struck.then(|| StrikethroughStyle { thickness: px(1.), color: None }),
                }
            })
            .collect();
        let styled = StyledText::new(SharedString::from(rich.text.clone())).with_runs(runs);
        let layout = styled.layout().clone();
        let mut text = InteractiveText::new(ElementId::from((SharedString::from("text"), part.1)), styled);
        if !rich.links.is_empty() {
            let (links, selection) = (rich.clone(), self.selection.clone());
            let ranges = rich.links.iter().map(|(range, _)| range.clone()).collect();
            text = text.on_click(ranges, move |at, window, cx| {
                if selection.as_ref().is_none_or(|selection| selection.is_empty()) {
                    crate::links::open(&links.links[at].1, window, cx);
                }
            });
        }
        let (hovered, chat) = (rich.clone(), self.chat.clone());
        text = text.tooltip(move |at, window, cx| preview(&hovered, at, chat.as_ref(), window, cx));
        let emoji: Vec<(usize, Arc<RenderImage>)> = rich
            .emoji
            .iter()
            .filter_map(|(range, code)| Some((range.start, server_emoji(self.chat.as_ref(), code, window, cx)?)))
            .collect();
        let (selection, placed, size) = (self.selection.clone(), rich.clone(), fs(look.emoji));
        let over = canvas(
            {
                let layout = layout.clone();
                move |_, _, _| {
                    if let Some(selection) = &selection {
                        selection.place(part, placed, layout);
                    }
                }
            },
            move |_, _, window, cx| {
                for (at, picture) in &emoji {
                    let Some(origin) = layout.position_for_index(*at) else { continue };
                    let origin = origin + point(px(1.), (layout.line_height() - size) / 2.);
                    paint_picture(Bounds::new(origin, size.into_square()), picture, window, cx);
                }
            },
        )
        .absolute()
        .size_full();
        div()
            .relative()
            .min_w_0()
            .text_size(fs(look.size))
            .line_height(fs(look.line))
            .cursor_text()
            .child(text)
            .child(over)
            .into_any_element()
    }

    pub fn body(&self, body: &Body, base: Look, window: &mut Window, cx: &mut App) -> AnyElement {
        match body {
            Body::Text(rich) => self.text(rich, base, window, cx),
            Body::Heading(level, rich) => self.text(rich, heading(*level), window, cx),
            Body::BigEmoji(rich) => self.text(rich, Look { size: 36., line: 48., emoji: 48., ..base }, window, cx),
            Body::Gap => div().h(px(8.)).into_any_element(),
            Body::Code(code) => div()
                .my(px(2.))
                .rounded(px(8.))
                .bg(rgb(style::CARD))
                .px(px(10.))
                .py(px(8.))
                .child(self.text(code, self::code(), window, cx))
                .into_any_element(),
            Body::Quote(inner) => {
                let inner = self.bodies(inner, base, window, cx);
                div()
                    .my(px(2.))
                    .border_l(px(3.))
                    .border_color(rgb(style::BORDER))
                    .pl(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(inner)
                    .into_any_element()
            }
            Body::List(items) => {
                let items: Vec<AnyElement> = items
                    .iter()
                    .map(|(mark, rich)| {
                        let at = self.drawn.borrow().len();
                        let text = self.text(rich, base, window, cx);
                        div()
                            .id(("item", at))
                            .flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex_none()
                                    .min_w(px(16.))
                                    .text_size(fs(base.size))
                                    .line_height(fs(base.line))
                                    .text_color(rgb(style::MUTED))
                                    .child(readable(mark.clone())),
                            )
                            .child(div().flex_1().min_w_0().child(text))
                            .into_any_element()
                    })
                    .collect();
                div().flex().flex_col().gap(px(2.)).children(items).into_any_element()
            }
            Body::Table { header, rows, align } => self.table(header, rows, align, base, window, cx),
        }
    }

    fn table(
        &self,
        header: &[Rc<Rich>],
        rows: &[Vec<Rc<Rich>>],
        align: &[Align],
        base: Look,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let widest = |at: usize| {
            let cells = std::iter::once(header.get(at)).chain(rows.iter().map(|row| row.get(at))).flatten();
            cells.map(|cell| cell.text.chars().count()).max().unwrap_or(1).clamp(3, 40)
        };
        let widths: Vec<Pixels> = (0..header.len()).map(|at| fs(widest(at) as f32 * 7.6) + px(26.)).collect();
        let head = Look { color: style::TITLE, weight: style::BOLD, ..base };
        let mut line = |cells: &[Rc<Rich>], look: Look, last: bool| {
            let cells: Vec<AnyElement> = (0..header.len())
                .map(|at| {
                    let cell = cells.get(at).map(|cell| self.text(cell, look, window, cx));
                    div()
                        .flex_none()
                        .w(widths[at])
                        .px(px(12.))
                        .py(px(5.))
                        .border_color(rgb(style::BORDER))
                        .when(at + 1 < header.len(), |cell| cell.border_r_1())
                        .when(!last, |cell| cell.border_b_1())
                        .flex()
                        .map(|cell| match align.get(at) {
                            Some(Align::Center) => cell.justify_center(),
                            Some(Align::Right) => cell.justify_end(),
                            _ => cell,
                        })
                        .children(cell)
                        .into_any_element()
                })
                .collect();
            div().flex().children(cells).into_any_element()
        };
        let mut lines = vec![line(header, head, rows.is_empty())];
        for (at, row) in rows.iter().enumerate() {
            lines.push(line(row, base, at + 1 == rows.len()));
        }
        div()
            .id(ElementId::from((SharedString::from("table"), self.tables.replace(self.tables.get() + 1))))
            .my(px(4.))
            .max_w_full()
            .overflow_x_scroll()
            .child(div().flex_none().border_1().border_color(rgb(style::BORDER)).rounded(px(6.)).children(lines))
            .flex()
            .into_any_element()
    }

    pub fn bodies(&self, bodies: &[Body], base: Look, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        bodies.iter().map(|body| self.body(body, base, window, cx)).collect()
    }
}

/// The texts of `bodies` in the order `Texts` draws them.
pub fn texts(bodies: &[Body]) -> Vec<Rc<Rich>> {
    let mut out = Vec::new();
    for body in bodies {
        match body {
            Body::Text(rich) | Body::Heading(_, rich) | Body::Code(rich) | Body::BigEmoji(rich) => {
                out.push(rich.clone())
            }
            Body::Quote(inner) => out.extend(texts(inner)),
            Body::List(items) => out.extend(items.iter().map(|(_, rich)| rich.clone())),
            Body::Table { header, rows, .. } => {
                for cells in std::iter::once(header).chain(rows) {
                    out.extend(cells.iter().take(header.len()).cloned());
                }
            }
            Body::Gap => {}
        }
    }
    out
}

trait Square {
    fn into_square(self) -> Size<Pixels>;
}

impl Square for Pixels {
    fn into_square(self) -> Size<Pixels> {
        size(self, self)
    }
}

/// Paints a picture whole inside `bounds`, an animated one at its frame of the moment.
pub fn paint_picture(bounds: Bounds<Pixels>, picture: &Arc<RenderImage>, window: &mut Window, cx: &App) {
    static START: OnceLock<Instant> = OnceLock::new();
    let real = picture.size(0);
    let (width, height) = (real.width.0 as f32, real.height.0 as f32);
    if width <= 0. || height <= 0. {
        return;
    }
    let scale = (f32::from(bounds.size.width) / width).min(f32::from(bounds.size.height) / height);
    let drawn = size(px(width * scale), px(height * scale));
    let origin =
        bounds.origin + point((bounds.size.width - drawn.width) / 2., (bounds.size.height - drawn.height) / 2.);
    let inside = Bounds::new(origin, drawn);
    let frames = picture.frame_count();
    let mut frame = 0;
    if frames > 1 && !cx.reduce_motion() {
        let delays: Vec<u128> =
            (0..frames).map(|at| std::time::Duration::from(picture.delay(at)).as_millis().max(20)).collect();
        let mut at = START.get_or_init(Instant::now).elapsed().as_millis() % delays.iter().sum::<u128>();
        frame = delays.iter().position(|delay| at.checked_sub(*delay).map(|rest| at = rest).is_none()).unwrap_or(0);
        window.request_animation_frame();
    }
    let _ = window.paint_image(inside, inside, Corners::default(), picture.clone(), frame, false);
}

fn emoji_path(chat: Option<&Chat>, code: &str) -> Option<String> {
    match chat? {
        Chat::Legacy(session) => session.custom_emoji(code),
        Chat::Native(session) => session.custom_emoji(code),
        Chat::WhatsApp(_) => None,
    }
}

/// The picture of a server emoji, once loaded.
pub fn server_emoji(chat: Option<&Chat>, code: &str, window: &Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    let path = emoji_path(chat, code)?;
    media::image(&widgets::provider(chat?), &path, window, cx)
}

/// An emoji that text fonts also draw (☺) asked for in colour.
pub fn colored(glyph: &str) -> SharedString {
    let mut chars = glyph.chars();
    match (chars.next(), chars.next()) {
        (Some(only), None) if only < '\u{1F000}' => format!("{glyph}\u{FE0F}").into(),
        _ => glyph.to_owned().into(),
    }
}

/// An emoji by shortcode, `side` pixels high: its glyph, the server's picture, or its code.
pub fn emoji(shortcode: &str, side: f32, chat: Option<&Chat>, window: &Window, cx: &mut App) -> AnyElement {
    let code = shortcode.trim_matches(':');
    // A glyph with no shortcode (WhatsApp sends any emoji) is keyed by itself.
    let glyph = rv_core::emoji::unicode(shortcode)
        .map(str::to_owned)
        .or_else(|| (!code.is_empty() && !code.is_ascii()).then(|| code.to_owned()));
    if let Some(glyph) = glyph {
        return div()
            .text_size(fs(side * 0.8))
            .line_height(fs(side))
            .child(readable(colored(&glyph)))
            .into_any_element();
    }
    match server_emoji(chat, code, window, cx) {
        Some(picture) => img(picture).size(fs(side)).object_fit(ObjectFit::Contain).into_any_element(),
        None => div().child(readable(format!(":{code}:"))).into_any_element(),
    }
}

/// What hovering a character shows: a mention's card, an emoji large with its
/// shortcode, a link's address.
fn preview(rich: &Rich, at: usize, chat: Option<&Chat>, window: &mut Window, cx: &mut App) -> Option<AnyView> {
    if let Some(link) = rich.link_at(at) {
        if let Some(username) = link.strip_prefix("rv-user:") {
            return crate::mentions::preview(username, chat?, window, cx);
        }
        return (!link.starts_with("rv-")).then(|| Tooltip::new(link.to_owned()).build(window, cx));
    }
    if let Some(code) = rich.emoji_at(at) {
        let picture = server_emoji(chat, code, window, cx)?;
        let code = code.to_owned();
        let card = Tooltip::element(move |_, _| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(img(picture.clone()).size(px(64.)).object_fit(ObjectFit::Contain))
                .child(readable(format!(":{code}:")))
        });
        return Some(card.build(window, cx));
    }
    let (glyph, code) = rv_core::emoji::at(&rich.text, at)?;
    let (glyph, code) = (glyph.to_owned(), code.to_owned());
    let card = Tooltip::element(move |_, _| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(div().text_size(px(42.)).line_height(px(54.)).child(readable(glyph.clone())))
            .child(readable(format!(":{code}:")))
    });
    Some(card.build(window, cx))
}
