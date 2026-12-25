//! The emoji picker: search, categories, a grid. In the composer, picking
//! inserts at the cursor and leaves the picker open for the next one; for a
//! reaction, one pick closes it. The server's own emoji have a tab of their
//! own and come first in a search.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::emoji;
use rv_core::provider::Chat;
use rv_desktop::i18n::t;

use crate::markdown_view;
use crate::style::{self, fs, readable};
use crate::ui::{self, Pressable, tip};
use crate::widgets;

const TABS: [(&str, &str); 8] = [
    ("people", "😀"),
    ("nature", "🐻"),
    ("food", "🍔"),
    ("activity", "⚽"),
    ("travel", "🚗"),
    ("objects", "💡"),
    ("symbols", "❤️"),
    ("flags", "🏳️"),
];
const COLUMNS: usize = 9;
const CELL: f32 = 40.;

thread_local! {
    static DRAWABLE: RefCell<HashMap<&'static str, bool>> = RefCell::default();
}

/// Whether this machine's fonts draw the glyph as one emoji: not as a box,
/// nor as the pieces of a sequence they do not know.
fn drawable(glyph: &'static str, window: &Window) -> bool {
    if let Some(known) = DRAWABLE.with_borrow(|known| known.get(glyph).copied()) {
        return known;
    }
    let measure = |text: &'static str| {
        let run = TextRun { len: text.len(), font: style::face(style::SANS), ..Default::default() };
        let line = window.text_system().shape_line(text.into(), px(22.), &[run], None);
        let unknown = line.runs.iter().any(|run| run.glyphs.iter().any(|glyph| glyph.id.0 == 0));
        (unknown, line.width)
    };
    let (_, reference) = measure("😀");
    let (unknown, width) = measure(glyph);
    let ok = !unknown && width * 2. <= reference * 3.;
    DRAWABLE.with_borrow_mut(|known| known.insert(glyph, ok));
    ok
}

/// What was picked: a standard emoji (its shortcode and glyph) or one of the
/// server's, by name.
#[derive(Clone)]
pub enum Pick {
    Standard(&'static str, &'static str),
    Custom(String),
}

impl Pick {
    /// As it goes in a text.
    pub fn text(&self) -> String {
        match self {
            Pick::Standard(_, glyph) => (*glyph).to_owned(),
            Pick::Custom(code) => format!(":{code}: "),
        }
    }

    /// As a reaction names it, without colons.
    pub fn code(&self) -> &str {
        match self {
            Pick::Standard(code, _) => code,
            Pick::Custom(code) => code,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Server,
    Category(&'static str),
}

/// Which standard emoji a picker offers (a reaction picker on Rocket.Chat:
/// only those it has a name for); every one when absent.
pub type Allowed = Option<Rc<dyn Fn(&str) -> bool>>;

type OnPick = Rc<dyn Fn(Pick, &mut Window, &mut App)>;

struct EmojiPicker {
    chat: Option<Chat>,
    custom: Vec<String>,
    search: Entity<InputState>,
    tab: Tab,
    cells: Vec<Pick>,
    scroll: UniformListScrollHandle,
    allowed: Allowed,
    pick: OnPick,
}

impl EmojiPicker {
    fn new(
        chat: Option<Chat>,
        custom: Vec<String>,
        allowed: Allowed,
        pick: OnPick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(":"));
        cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => this.fill(window, cx),
            InputEvent::PressEnter { .. } => {
                if let Some(first) = this.cells.first().cloned() {
                    (this.pick)(first, window, cx);
                }
            }
            _ => {}
        })
        .detach();
        let mut this = EmojiPicker {
            chat,
            custom,
            search,
            tab: Tab::Category("people"),
            cells: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            allowed,
            pick,
        };
        this.fill(window, cx);
        this
    }

    fn fill(&mut self, window: &Window, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim_matches(':').to_lowercase();
        let (own, codes): (Vec<String>, Vec<&'static str>) = match self.tab {
            _ if !query.is_empty() => (
                self.custom.iter().filter(|code| code.to_lowercase().contains(&query)).cloned().collect(),
                emoji::complete(&query, 180).into_iter().map(|(code, _)| code).collect(),
            ),
            Tab::Server => (self.custom.clone(), Vec::new()),
            Tab::Category(name) => (Vec::new(), emoji::category(name).to_vec()),
        };
        let standard = codes
            .into_iter()
            .filter(|code| self.allowed.as_ref().is_none_or(|allowed| allowed(code)))
            .filter_map(|code| emoji::unicode(code).map(|glyph| (code, glyph)))
            .filter(|(_, glyph)| drawable(glyph, window))
            .map(|(code, glyph)| Pick::Standard(code, glyph));
        self.cells = own.into_iter().map(Pick::Custom).chain(standard).collect();
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn open_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.fill(window, cx);
    }

    fn cell(&self, pick: &Pick, window: &Window, cx: &mut App) -> AnyElement {
        let code: SharedString = format!(":{}:", pick.code()).into();
        let (run, picked) = (self.pick.clone(), pick.clone());
        div()
            .id(code.clone())
            .pressable(Role::Button)
            .aria_label(code.clone())
            .size(px(CELL))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|cell| cell.bg(rgb(style::BORDER)))
            .tooltip(tip(code))
            .on_click(move |_, window, cx| run(picked.clone(), window, cx))
            .map(|cell| match pick {
                Pick::Standard(_, glyph) => {
                    cell.text_size(px(22.)).line_height(px(28.)).child(readable(markdown_view::colored(glyph)))
                }
                Pick::Custom(code) => cell.children(
                    markdown_view::server_emoji(self.chat.as_ref(), code, window, cx)
                        .map(|picture| img(picture).size(px(28.)).object_fit(ObjectFit::Contain)),
                ),
            })
            .into_any_element()
    }

    fn tab(&self, tab: Tab, name: SharedString, face: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id(name.clone())
            .pressable(Role::Tab)
            .aria_label(name.clone())
            .flex_1()
            .h(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .text_size(px(18.))
            .cursor_pointer()
            .when(self.tab == tab, |button| button.bg(rgb(style::RAISED)))
            .hover(|button| button.bg(rgb(style::BORDER)))
            .tooltip(tip(name))
            .on_click(cx.listener(move |this, _, window, cx| this.open_tab(tab, window, cx)))
            .child(face)
            .into_any_element()
    }
}

impl Render for EmojiPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let server = self.custom.first().cloned().map(|code| {
            let face = markdown_view::emoji(&code, 22., self.chat.as_ref(), window, cx);
            self.tab(Tab::Server, t("emoji.server").into(), face, cx)
        });
        let tabs: Vec<AnyElement> = TABS
            .into_iter()
            .map(|(name, glyph)| self.tab(Tab::Category(name), name.into(), glyph.into_any_element(), cx))
            .collect();
        div()
            .w(px(CELL * COLUMNS as f32 + 20.))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(widgets::pill(&self.search, window, cx).child(Input::new(&self.search).appearance(false)))
            .child(div().flex().gap(px(2.)).children(server).children(tabs))
            .child(
                div()
                    .relative()
                    .h(px(CELL * 7.))
                    .text_size(fs(14.))
                    .child(
                        uniform_list(
                            "emoji-grid",
                            self.cells.len().div_ceil(COLUMNS),
                            cx.processor(|this, rows: std::ops::Range<usize>, window, cx| {
                                rows.map(|row| {
                                    let cells = this.cells.chunks(COLUMNS).nth(row).unwrap_or_default();
                                    div().flex().children(
                                        cells.iter().map(|pick| this.cell(pick, window, cx)).collect::<Vec<_>>(),
                                    )
                                })
                                .collect::<Vec<_>>()
                            }),
                        )
                        .size_full()
                        .track_scroll(&self.scroll),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

/// Opens the picker. Without `custom`, standard emoji only (a private
/// conversation reacts with nothing else); `once` closes it after a pick;
/// `allowed` narrows the standard emoji.
#[allow(clippy::too_many_arguments)]
pub fn open(
    at: Point<Pixels>,
    corner: Anchor,
    chat: Option<Chat>,
    custom: Vec<String>,
    once: bool,
    allowed: Allowed,
    pick: impl Fn(Pick, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let pick = Rc::new(move |chosen: Pick, window: &mut Window, cx: &mut App| {
        if once {
            ui::close_popup(window, cx);
        }
        pick(chosen, window, cx);
    });
    let picker = cx.new(|cx| EmojiPicker::new(chat, custom, allowed, pick, window, cx));
    let search = picker.read(cx).search.clone();
    ui::popover(at, corner, picker, window, cx);
    search.update(cx, |search, cx| search.focus(window, cx));
}

/// The server's emoji of an account, by name.
pub fn custom_names(chat: &Chat) -> Vec<String> {
    match chat {
        Chat::Legacy(session) => session.custom_emoji_names(),
        Chat::Native(session) => session.custom_emoji_names(),
        Chat::WhatsApp(_) => Vec::new(),
    }
}
