//! The emoji picker: search, categories, a grid. In the composer, picking
//! inserts at the cursor and leaves the picker open for the next one; for a
//! reaction, one pick closes it. The server's own emoji have a tab of their
//! own and come first in a search.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::Icon;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
pub use rv_core::emoji_picker::Pick;
use rv_core::emoji_picker::{HANDS, Preferences, TABS};
use rv_core::provider::Chat;
use rv_desktop::i18n::t;
use rv_desktop::secrets;

use crate::markdown_view;
use crate::style::{self, fs, readable};
use crate::ui::{self, Pressable, tip};
use crate::widgets;

const COLUMNS: usize = 8;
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

enum Row {
    Title(&'static str),
    Cells(std::ops::Range<usize>),
}

/// Which standard emoji a picker offers (a reaction picker on Rocket.Chat:
/// only those it has a name for); every one when absent.
pub type Allowed = Option<Rc<dyn Fn(&str) -> bool>>;

type OnPick = Rc<dyn Fn(Pick, &mut Window, &mut App)>;

struct EmojiPicker {
    chat: Option<Chat>,
    custom: Vec<String>,
    search: Entity<InputState>,
    tab: &'static str,
    rows: Vec<Row>,
    index: usize,
    prefs: Preferences,
    tones: bool,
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
        let account =
            chat.as_ref().map(|chat| secrets::account_key(chat.info())).or_else(secrets::active).unwrap_or_default();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("emoji.search")));
        cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => this.fill(window, cx),
            InputEvent::PressEnter { .. } => {
                this.choose(this.index, window, cx);
            }
            _ => {}
        })
        .detach();
        let mut this = EmojiPicker {
            chat,
            custom,
            search,
            tab: "recent",
            rows: Vec::new(),
            index: 0,
            prefs: Preferences::open(&rv_desktop::config_dir(), &account),
            tones: false,
            cells: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            allowed,
            pick,
        };
        this.fill(window, cx);
        this
    }

    fn fill(&mut self, window: &Window, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value();
        self.cells.clear();
        self.rows.clear();
        self.index = 0;
        for section in self
            .prefs
            .sections(self.tab, &query, &self.custom, |code| self.allowed.as_ref().is_none_or(|allowed| allowed(code)))
        {
            let start = self.cells.len();
            self.cells.extend(section.cells.into_iter().filter(|pick| match pick {
                Pick::Standard(_, glyph) => drawable(glyph, window),
                Pick::Custom(_) => true,
            }));
            if start == self.cells.len() {
                continue;
            }
            self.rows.push(Row::Title(section.name));
            for i in (start..self.cells.len()).step_by(COLUMNS) {
                self.rows.push(Row::Cells(i..(i + COLUMNS).min(self.cells.len())));
            }
        }
        if self.rows.is_empty() {
            self.rows.push(Row::Title("none"))
        }
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pick) = self.cells.get(index).cloned() {
            self.prefs.record(matches!(pick, Pick::Custom(_)), pick.code());
            (self.pick)(pick, window, cx);
        }
    }

    fn walk(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.cells.is_empty() || event.keystroke.modifiers != Modifiers::default() {
            return;
        }
        let horizontal = self.search.read(cx).value().is_empty();
        let last = self.cells.len() - 1;
        self.index = match event.keystroke.key.as_str() {
            "left" if horizontal => self.index.saturating_sub(1),
            "right" if horizontal => (self.index + 1).min(last),
            "up" | "down" => {
                let mut ranges = self.rows.iter().filter_map(|row| match row {
                    Row::Cells(range) => Some(range),
                    _ => None,
                });
                let mut previous = None;
                let mut target = self.index;
                while let Some(range) = ranges.next() {
                    if range.contains(&self.index) {
                        let next = if event.keystroke.key == "up" { previous } else { ranges.next() };
                        if let Some(next) = next {
                            target = (next.start + self.index - range.start).min(next.end - 1);
                        }
                        break;
                    }
                    previous = Some(range);
                }
                target
            }
            _ => return,
        };
        if let Some(row) =
            self.rows.iter().position(|row| matches!(row,Row::Cells(indices) if indices.contains(&self.index)))
        {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn image(&self, pick: &Pick, side: f32, window: &Window, cx: &mut App) -> AnyElement {
        match pick {
            Pick::Standard(_, glyph) => div()
                .text_size(fs(side * 0.8))
                .line_height(fs(side))
                .child(readable(markdown_view::colored(glyph)))
                .into_any_element(),
            Pick::Custom(code) => match markdown_view::server_emoji(self.chat.as_ref(), code, window, cx) {
                Some(image) => img(image).size(fs(side)).object_fit(ObjectFit::Contain).into_any_element(),
                None => div().size(fs(side)).rounded(px(7.)).bg(rgb(style::BORDER)).into_any_element(),
            },
        }
    }

    fn cell(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let pick = &self.cells[index];
        let code: SharedString = format!(":{}:", pick.code()).into();
        div()
            .id(("emoji-pick", index))
            .pressable(Role::Button)
            .aria_label(code)
            .size(px(CELL))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .when(index == self.index, |cell| cell.bg(rgb(style::BORDER)))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over && this.index != index {
                    this.index = index;
                    cx.notify()
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.choose(index, window, cx)))
            .child(self.image(pick, 28., window, cx))
            .into_any_element()
    }

    fn tab(&self, tab: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let name = t(&format!("emoji.{tab}"));
        let selected = self.tab == tab && self.search.read(cx).value().is_empty();
        div()
            .id(tab)
            .pressable(Role::Tab)
            .aria_label(name)
            .aria_selected(selected)
            .flex_1()
            .h(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .border_b_2()
            .border_color(if selected { rgb(style::CYAN).into() } else { style::alpha(style::LINE, 0.) })
            .text_color(rgb(if selected { style::CYAN } else { style::MUTED }))
            .cursor_pointer()
            .hover(|button| button.bg(rgb(style::BORDER)))
            .tooltip(tip(name))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.tab = tab;
                this.search.update(cx, |field, cx| field.set_value("", window, cx));
                this.fill(window, cx);
            }))
            .child(Icon::empty().path(format!("emoji-tabs/{tab}")).size(px(17.)))
            .into_any_element()
    }

    fn footer(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut footer =
            div().flex().gap(px(5.)).items_center().pt(px(7.)).h(px(42.)).border_t_1().border_color(rgb(style::BORDER));
        if !self.tones {
            let mut preview = div().flex().items_center().gap(px(8.)).min_w_0().flex_1().text_size(fs(13.));
            if let Some(pick) = self.cells.get(self.index) {
                preview = preview
                    .child(self.image(pick, 32., window, cx))
                    .child(div().truncate().child(readable(format!(":{}:", pick.code()))));
            }
            footer = footer.child(preview);
        }
        for (i, &glyph) in HANDS.iter().enumerate() {
            if !self.tones && self.prefs.tone() != i {
                continue;
            }
            footer = footer.child(
                div()
                    .id(("emoji-tone", i))
                    .pressable(Role::Button)
                    .aria_label(format!("{} {glyph}", t("emoji.tone")))
                    .tooltip(tip(t("emoji.tone")))
                    .size(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(20.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|cell| cell.bg(rgb(style::BORDER)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.tones {
                            this.prefs.set_tone(i);
                            this.fill(window, cx)
                        }
                        this.tones = !this.tones;
                        cx.notify();
                    }))
                    .child(readable(glyph)),
            );
        }
        footer.into_any_element()
    }
}

impl Render for EmojiPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs: Vec<_> = TABS
            .into_iter()
            .filter(|name| *name != "server" || !self.custom.is_empty())
            .map(|tab| self.tab(tab, cx))
            .collect();
        let height = (window.viewport_size().height - px(176.)).clamp(px(CELL * 2.), px(CELL * 7.));
        div()
            .w(px(CELL * COLUMNS as f32 + 22.))
            .p(px(9.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .capture_key_down(cx.listener(Self::walk))
            .child(widgets::pill(&self.search, window, cx).child(Input::new(&self.search).appearance(false)))
            .child(div().id("emoji-categories").role(Role::TabList).flex().gap(px(2.)).children(tabs))
            .child(
                div()
                    .relative()
                    .h(height)
                    .child(
                        uniform_list(
                            "emoji-grid",
                            self.rows.len(),
                            cx.processor(|this, rows: std::ops::Range<usize>, window, cx| {
                                rows.map(|row| {
                                    let line = div().h(px(CELL)).flex().items_center();
                                    match &this.rows[row] {
                                        Row::Title(name) => line
                                            .pl(px(5.))
                                            .text_size(fs(13.))
                                            .font_weight(style::BOLD)
                                            .text_color(rgb(style::NAME))
                                            .child(t(&format!("emoji.{name}"))),
                                        Row::Cells(indices) => line.children(
                                            indices.clone().map(|i| this.cell(i, window, cx)).collect::<Vec<_>>(),
                                        ),
                                    }
                                })
                                .collect::<Vec<_>>()
                            }),
                        )
                        .size_full()
                        .track_scroll(&self.scroll),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
            .child(self.footer(window, cx))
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
    ui::animated_popup(at, corner, move |_, _| picker.clone().into_any_element(), window, cx);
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
