//! A list of messages, newest at the bottom, shared by rooms and threads.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::*;
use rv_core::diff::{Splice, diff_sorted};
use rv_core::native::receipts::{self, Receipt};
use rv_core::provider::Chat;
use rv_core::store::MessageRow;
use rv_desktop::i18n::{t, tn};

use crate::assets::icon;
use crate::markdown_view::Texts;
use crate::rich::Rich;
use crate::rows::{self, Content, Display, Editing, Emit, Kept, RowCx, RowEvent};
use crate::selection::Selection;
use crate::style::{self, fs};
use crate::ui::{Tasks, tip};

/// Distance from the list's edge where a selection being dragged scrolls it.
const EDGE: f32 = 28.;
/// This close to the end the list counts as at its end.
const NEAR: f32 = 48.;

pub enum ListEvent {
    /// The oldest message loaded came into view.
    Top,
    Bottom,
    /// What is on screen changed.
    Visible,
    /// The button back to the latest message, before it scrolls.
    Latest,
}

pub struct MessageList {
    state: ListState,
    rows: Vec<Display>,
    content: HashMap<String, Rc<Content>>,
    chat: Option<Chat>,
    me: String,
    /// (last seen, my id): the first later message from someone else gets the marker.
    unread_after: Option<(i64, String)>,
    /// The "Seen" line under my latest message, where the provider tells it.
    receipt: Option<Receipt>,
    /// The marker has been on screen, or the pill clicked: the pill is done.
    marker_seen: bool,
    new_pill: Option<SharedString>,
    jump: bool,
    /// Showing a stretch of history away from the present: never pinned, the
    /// button back to the latest always there.
    detached: bool,
    editing: Option<(Editing, Vec<Subscription>)>,
    /// A message to scroll to once it is loaded.
    revealing: Option<String>,
    /// The message marked by the last reveal.
    highlighted: Option<String>,
    selection: Rc<Selection>,
    kept: Rc<Kept>,
    pointer: Point<Pixels>,
    autoscroll: Option<Task<()>>,
    /// What the rows' photos and emoji were read at (Vibez, WhatsApp).
    version: String,
    at_top: bool,
}

/// Who writes my messages: WhatsApp's are signed "me".
fn author_of(chat: Option<&Chat>) -> String {
    match chat {
        Some(Chat::WhatsApp(_)) => "me".to_owned(),
        Some(chat) => chat.info().user_id.clone(),
        None => String::new(),
    }
}

impl EventEmitter<RowEvent> for MessageList {}
impl EventEmitter<ListEvent> for MessageList {}

impl MessageList {
    pub fn new(chat: Option<Chat>, cx: &mut Context<Self>) -> Self {
        let state = ListState::new(0, ListAlignment::Top, px(600.));
        state.set_follow_mode(FollowMode::Tail);
        let weak = cx.weak_entity();
        state.set_scroll_handler(move |_, _, cx| {
            let weak = weak.clone();
            cx.defer(move |cx| {
                let _ = weak.update(cx, |this, cx| this.moved(cx));
            });
        });
        let me = author_of(chat.as_ref());
        MessageList {
            state,
            rows: Vec::new(),
            content: HashMap::new(),
            chat,
            me,
            unread_after: None,
            receipt: None,
            marker_seen: false,
            new_pill: None,
            jump: false,
            detached: false,
            editing: None,
            revealing: None,
            highlighted: None,
            selection: Rc::default(),
            kept: Rc::default(),
            pointer: Point::default(),
            autoscroll: None,
            version: String::new(),
            at_top: false,
        }
    }

    pub fn set_chat(&mut self, chat: Option<Chat>, cx: &mut Context<Self>) {
        self.me = author_of(chat.as_ref());
        self.chat = chat;
        self.rebind(cx);
    }

    fn away(&self) -> Pixels {
        let Some(last) = self.rows.len().checked_sub(1) else { return px(0.) };
        let view = self.state.viewport_bounds();
        match self.state.bounds_for_item(last) {
            Some(bounds) => bounds.bottom() - view.bottom(),
            None if view.size.height <= px(0.) => px(0.),
            None => px(f32::MAX),
        }
    }

    pub fn is_pinned(&self) -> bool {
        !self.detached && (self.state.is_following_tail() || self.away() <= px(NEAR))
    }

    fn pin(&self) {
        self.state.set_follow_mode(FollowMode::Tail);
        self.state.scroll_to_end();
    }

    /// The list scrolled, or its rows changed and were laid out.
    fn moved(&mut self, cx: &mut Context<Self>) {
        let page = self.state.viewport_bounds().size.height;
        if page <= px(0.) {
            return;
        }
        let away = self.away();
        let jump = self.detached || away > page;
        let pill = self.pill();
        if jump != self.jump || pill != self.new_pill {
            self.jump = jump;
            self.new_pill = pill;
            cx.notify();
        }
        let at_top = self.near_top();
        if at_top && !self.at_top {
            cx.emit(ListEvent::Top);
        }
        self.at_top = at_top;
        if away <= px(1.) {
            cx.emit(ListEvent::Bottom);
        }
        cx.emit(ListEvent::Visible);
        let shown = self.on_screen_range();
        let rows: Vec<MessageRow> = self.rows[shown].iter().map(|d| d.row.clone()).collect();
        crate::translation::visible(&rows, self.chat.clone().as_ref(), cx);
    }

    /// Close enough to the oldest row to ask for older ones: early, so that
    /// they come while that row, which then loses its header, is out of view.
    fn near_top(&self) -> bool {
        !self.rows.is_empty() && self.state.logical_scroll_top().item_ix < 25
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        cx.later(120, |this, cx| {
            this.at_top &= this.near_top();
            this.moved(cx);
        });
    }

    fn on_screen_range(&self) -> std::ops::Range<usize> {
        let first = self.state.logical_scroll_top().item_ix.min(self.rows.len());
        let shown = (first..self.rows.len()).take_while(|at| self.state.item_is_below_viewport(*at) == Some(false));
        first..first + shown.count()
    }

    /// The pill shows while the marker is above the view, until it has been seen.
    fn pill(&mut self) -> Option<SharedString> {
        let at = self.rows.iter().position(|d| d.new_marker)?;
        if self.marker_seen {
            return None;
        }
        if self.state.item_is_above_viewport(at)? {
            let (since, me) = self.unread_after.clone().unwrap_or((self.rows[at].row.ts, String::new()));
            let count =
                self.rows[at..].iter().filter(|d| d.row.author_id != me && d.row.outbox_status.is_none()).count();
            let words = tn("room.new_since", count as i64).replace("{time}", &rows::short_time(since));
            return Some(format!("↑ {words}").into());
        }
        self.marker_seen = self.state.item_is_below_viewport(at) == Some(false);
        None
    }

    /// Encrypted rows opened when unlocked: everything downstream reads them as clear ones.
    fn opened(&self, rows: Vec<MessageRow>) -> Vec<MessageRow> {
        match self.chat.as_ref().and_then(Chat::legacy) {
            Some(session) => rows.into_iter().map(|row| session.open_row(row)).collect(),
            None => rows,
        }
    }

    /// Applies the new rows as splices, keeping the scroll position.
    pub fn set_rows(&mut self, fresh: Vec<MessageRow>, cx: &mut Context<Self>) {
        let mut fresh = rows::group(self.opened(fresh));
        if let Some((seen, me)) = &self.unread_after {
            rv_core::timeline::mark_new(&mut fresh, *seen, me);
        }
        if let Some(receipt) = &self.receipt {
            receipts::place(&mut fresh, Some(receipt));
        }
        let splices = diff_sorted(
            &self.rows,
            &fresh,
            |d| (d.row.ts, d.row.id.clone()),
            |a, b| (a.row.ts, &a.row.id) < (b.row.ts, &b.row.id),
            |_, _| true,
        );
        self.apply(fresh, splices, false, cx);
    }

    /// Rows already in the server's own order (Vibez, WhatsApp). `version`
    /// moves when their photos or emoji did.
    pub fn set_ordered_rows(&mut self, fresh: Vec<Display>, version: String, cx: &mut Context<Self>) {
        let all = self.version != version;
        if self.rows == fresh && !all {
            return;
        }
        self.version = version;
        let old = &self.rows;
        let same = |a: &Display, b: &Display| a.row.id == b.row.id;
        let prefix = old.iter().zip(&fresh).take_while(|(a, b)| same(a, b)).count();
        let suffix =
            old[prefix..].iter().rev().zip(fresh[prefix..].iter().rev()).take_while(|(a, b)| same(a, b)).count();
        let splice = Splice { at: prefix, remove: old.len() - prefix - suffix, insert: prefix..fresh.len() - suffix };
        let splices = if splice.remove == 0 && splice.insert.is_empty() { Vec::new() } else { vec![splice] };
        self.apply(fresh, splices, all, cx);
    }

    fn apply(&mut self, fresh: Vec<Display>, splices: Vec<Splice>, all: bool, cx: &mut Context<Self>) {
        let pinned = self.is_pinned();
        let old: HashMap<&str, &Display> = self.rows.iter().map(|d| (d.row.id.as_str(), d)).collect();
        let changed: Vec<usize> = fresh
            .iter()
            .enumerate()
            .filter(|(_, d)| all || old.get(d.row.id.as_str()).is_none_or(|was| *was != *d))
            .map(|(at, _)| at)
            .collect();
        for splice in &splices {
            self.state.splice(splice.at..splice.at + splice.remove, splice.insert.len());
        }
        for at in changed {
            self.content.remove(&fresh[at].row.id);
            self.state.remeasure_items(at..at + 1);
        }
        self.rows = fresh;
        self.forget_gone();
        if pinned {
            self.pin();
        }
        let waiting = self.revealing.clone();
        if let Some(id) = waiting.filter(|id| self.position(id).is_some()) {
            self.reveal(&id, cx);
        }
        self.settle(cx);
        cx.notify();
    }

    fn forget_gone(&mut self) {
        let ids: std::collections::HashSet<&str> = self.rows.iter().map(|d| d.row.id.as_str()).collect();
        self.content.retain(|id, _| ids.contains(id.as_str()));
        self.kept.retain(|id| ids.contains(id));
        self.selection.set_order(self.rows.iter().map(|d| d.row.id.as_str()));
    }

    /// Empties the list and pins it to the bottom again.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.selection.clear();
        self.rows.clear();
        self.forget_gone();
        self.state.reset(0);
        self.pin();
        self.new_pill = None;
        self.jump = false;
        self.at_top = false;
        self.version.clear();
        cx.notify();
    }

    /// Every row read and drawn again, same data.
    pub fn rebind(&mut self, cx: &mut Context<Self>) {
        let pinned = self.is_pinned();
        if let Some(session) = self.chat.as_ref().and_then(Chat::legacy) {
            for d in &mut self.rows {
                d.row = session.open_row(d.row.clone());
            }
        }
        self.content.clear();
        self.state.remeasure_items(0..self.rows.len());
        if pinned {
            self.pin();
        }
        self.settle(cx);
        cx.notify();
    }

    fn position(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|d| d.row.id == id)
    }

    /// Something in the message's row changed its height.
    pub fn refresh(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(at) = self.position(id) {
            self.state.remeasure_items(at..at + 1);
        }
        cx.notify();
    }

    /// What stands under any of the rows may have changed.
    pub fn remeasure(&mut self, cx: &mut Context<Self>) {
        let pinned = self.is_pinned();
        self.state.remeasure_items(0..self.rows.len());
        if pinned {
            self.pin();
        }
        self.settle(cx);
        cx.notify();
    }

    pub fn set_receipt(&mut self, receipt: Option<Receipt>) {
        self.receipt = receipt;
    }

    pub fn set_unread_after(&mut self, after: Option<(i64, String)>, cx: &mut Context<Self>) {
        self.unread_after = after;
        self.marker_seen = false;
        self.new_pill = None;
        cx.notify();
    }

    pub fn set_detached(&mut self, detached: bool, cx: &mut Context<Self>) {
        self.detached = detached;
        if detached {
            self.state.set_follow_mode(FollowMode::Normal);
            self.jump = true;
        }
        cx.notify();
    }

    pub fn is_detached(&self) -> bool {
        self.detached
    }

    pub fn scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.pin();
        self.settle(cx);
        cx.notify();
    }

    /// The button back to the latest message.
    pub fn jump(&mut self, cx: &mut Context<Self>) {
        cx.emit(ListEvent::Latest);
        // The page may drop the stretch of history shown first.
        cx.later(0, |this, cx| {
            if !this.detached {
                this.scroll_to_bottom(cx);
            }
        });
    }

    /// Turns the message's row into an editor holding `text`.
    pub fn start_edit(&mut self, row: &MessageRow, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let post = self.content_of(row).post;
        let (title, body) = match rv_core::teams::translate::post_parts(text).filter(|_| post) {
            Some((title, body)) => (title.to_owned(), body.to_owned()),
            None => (String::new(), text.to_owned()),
        };
        let input = cx.new(|cx| {
            let mut input = TextareaState::new(window, cx).auto_grow(1, 10).submit_on_enter(true);
            input.set_value(body, window, cx);
            input
        });
        let subject = post
            .then(|| cx.new(|cx| InputState::new(window, cx).placeholder(t("composer.subject")).default_value(title)));
        let mut watched = vec![cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => cx.emit(RowEvent::SaveEdit),
            InputEvent::Change => {
                if let Some(id) = this.editing() {
                    this.refresh(&id, cx);
                }
            }
            _ => {}
        })];
        watched.extend(subject.as_ref().map(|subject| {
            cx.subscribe(subject, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    cx.emit(RowEvent::SaveEdit);
                }
            })
        }));
        let end = input.read(cx).value().len();
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.set_selected_range(end..end, cx);
        });
        let previous = self.editing();
        self.editing = Some((Editing { id: row.id.clone(), text: input, subject }, watched));
        if let Some(id) = previous {
            self.refresh(&id, cx);
        }
        self.refresh(&row.id, cx);
        if let Some(at) = self.position(&row.id) {
            self.state.scroll_to_reveal_item(at);
        }
    }

    /// Ends the edit: the message id and the text typed.
    pub fn stop_edit(&mut self, cx: &mut Context<Self>) -> Option<(String, String)> {
        let (editing, _) = self.editing.take()?;
        self.refresh(&editing.id, cx);
        let text = editing.text.read(cx).value().to_string();
        let text = match &editing.subject {
            Some(subject) => rv_core::teams::translate::post_draft(&subject.read(cx).value(), &text),
            None => text,
        };
        Some((editing.id, text))
    }

    pub fn editing(&self) -> Option<String> {
        self.editing.as_ref().map(|(editing, _)| editing.id.clone())
    }

    /// Scrolls to the message and marks it a moment; if it is not loaded yet,
    /// as soon as it is.
    pub fn reveal(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(at) = self.position(id) else {
            self.revealing = Some(id.to_owned());
            return;
        };
        self.revealing = None;
        self.highlighted = Some(id.to_owned());
        let room = self.state.viewport_bounds().size.height;
        self.state.scroll_to(ListOffset { item_ix: at, offset_in_item: px(0.) });
        // A third of the page of what came before it, so it reads in place.
        self.state.scroll_by(-room / 3.);
        let id = id.to_owned();
        cx.later(2500, move |this, cx| {
            if this.highlighted.as_ref() == Some(&id) {
                this.highlighted = None;
                cx.notify();
            }
        });
        self.settle(cx);
        cx.notify();
    }

    /// Drops a reveal waiting for a message that never came.
    pub fn forget_reveal(&mut self) {
        self.revealing = None;
    }

    /// A reveal is under way: the list must not jump to the bottom meanwhile.
    pub fn holds_reveal(&self) -> bool {
        self.revealing.is_some() || self.highlighted.is_some()
    }

    pub fn row(&self, id: &str) -> Option<MessageRow> {
        self.rows.iter().find(|d| d.row.id == id).map(|d| d.row.clone())
    }

    /// My latest message still mine to change: sent, and not a system one.
    pub fn last_mine(&self) -> Option<MessageRow> {
        let mine = |r: &&MessageRow| {
            r.author_id == self.me
                && r.outbox_status.is_none()
                && rv_core::actions::has_actions(r.system_type.as_deref(), r.text.as_deref())
        };
        self.rows.iter().rev().map(|d| &d.row).find(mine).cloned()
    }

    /// The newest message on screen the server has.
    pub fn visible_confirmed_id(&self) -> Option<String> {
        let shown = self.on_screen_range();
        self.rows[shown].iter().rev().find(|d| d.row.outbox_status.is_none()).map(|d| d.row.id.clone())
    }

    pub fn oldest(&self) -> Option<&MessageRow> {
        self.rows.first().map(|d| &d.row)
    }

    pub fn texts(&self) -> Vec<String> {
        self.rows.iter().map(|d| d.row.text.clone().unwrap_or_default()).collect()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn selection_text(&self) -> Option<String> {
        let chat = self.chat.as_ref();
        self.selection.text(|id| {
            let Some(row) = self.row(id) else { return Vec::new() };
            Content::of(&row, chat, &self.me).texts()
        })
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.selection.clear() {
            cx.notify();
        }
    }

    fn content_of(&mut self, row: &MessageRow) -> Rc<Content> {
        if let Some(content) = self.content.get(&row.id) {
            return content.clone();
        }
        let content = Rc::new(Content::of(row, self.chat.as_ref(), &self.me));
        self.content.insert(row.id.clone(), content.clone());
        content
    }

    fn row_element(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(display) = self.rows.get(at).cloned() else { return div().into_any_element() };
        let content = self.content_of(&display.row);
        let id = SharedString::from(display.row.id.clone());
        let row = RowCx {
            id: id.clone(),
            chat: self.chat.clone(),
            me: self.me.clone(),
            emit: Emit(cx.weak_entity()),
            selection: self.selection.clone(),
            kept: self.kept.clone(),
            texts: Texts::new(id.clone(), self.chat.clone(), self.selection.clone()),
        };
        let editing = self.editing.as_ref().map(|(editing, _)| editing.clone()).filter(|e| e.id == display.row.id);
        let revealed = self.highlighted.as_deref() == Some(display.row.id.as_str());
        let element = rows::message(&display, &content, editing.as_ref(), revealed, &row, window, cx);
        self.selection.set_texts(&id, row.texts.drawn());
        div().id(ElementId::from(id)).w_full().child(element).into_any_element()
    }

    /// Near the list's top or bottom, a selection being dragged scrolls it
    /// and follows the text coming into view.
    fn follow_drag(&mut self, cx: &mut Context<Self>) {
        let step = |this: &Self| {
            let view = this.state.viewport_bounds();
            let (above, below) = (
                f32::from(view.top()) + EDGE - f32::from(this.pointer.y),
                f32::from(this.pointer.y - view.bottom()) + EDGE,
            );
            if above > 0. {
                -above.clamp(4., 60.)
            } else if below > 0. {
                below.clamp(4., 60.)
            } else {
                0.
            }
        };
        if step(self) == 0. {
            self.autoscroll = None;
            return;
        }
        if self.autoscroll.is_some() {
            return;
        }
        self.autoscroll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(40)).await;
                let going = this.update(cx, |this, cx| {
                    let step = step(this);
                    if step == 0. || !this.selection.dragging() {
                        this.autoscroll = None;
                        return false;
                    }
                    this.state.scroll_by(px(step));
                    this.selection.drag(this.pointer);
                    this.moved(cx);
                    cx.notify();
                    true
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        }));
    }
}

/// `plain` for a text drawn outside a message.
pub fn plain(text: &str) -> Rc<Rich> {
    Rc::new(Rich::plain(text))
}

impl Render for MessageList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selection = self.selection.clone();
        let shadow = || BoxShadow {
            color: hsla(0., 0., 0., 0.8),
            offset: point(px(0.), px(6.)),
            blur_radius: px(16.),
            spread_radius: px(-6.),
            inset: false,
        };
        div()
            .id("messages")
            .relative()
            .size_full()
            .min_h_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.selection.press(event.position, event.click_count);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if !this.selection.dragging() {
                    return;
                }
                if event.pressed_button != Some(MouseButton::Left) {
                    this.selection.release();
                    this.autoscroll = None;
                    return;
                }
                this.pointer = event.position;
                if this.selection.drag(event.position) {
                    cx.notify();
                }
                this.follow_drag(cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.selection.release();
                    this.autoscroll = None;
                }),
            )
            .child(canvas(move |_, _, _| selection.begin_frame(), |_, _, _, _| {}).absolute().size_0())
            .child(list(self.state.clone(), cx.processor(Self::row_element)).size_full().pb(px(8.)))
            .vertical_scrollbar(&self.state)
            .children(self.new_pill.clone().map(|words| {
                div().absolute().top(px(10.)).left_0().right_0().flex().justify_center().child(
                    div()
                        .id("new-pill")
                        .role(Role::Button)
                        .aria_label(words.clone())
                        .px(px(14.))
                        .py(px(4.))
                        .rounded_full()
                        .bg(rgb(style::PINK))
                        .hover(|pill| pill.bg(rgb(0xFF7FB6)))
                        .shadow(vec![shadow()])
                        .text_size(fs(12.))
                        .font_weight(style::BOLD)
                        .text_color(rgb(0x1A1726))
                        .cursor_pointer()
                        .child(words)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.marker_seen = true;
                            this.new_pill = None;
                            if let Some(id) = this.rows.iter().find(|d| d.new_marker).map(|d| d.row.id.clone()) {
                                this.reveal(&id, cx);
                            }
                        })),
                )
            }))
            .children(self.jump.then(|| {
                div()
                    .id("jump-latest")
                    .role(Role::Button)
                    .aria_label(t("room.latest"))
                    .absolute()
                    .right(px(18.))
                    .bottom(px(12.))
                    .size(px(40.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(style::BORDER))
                    .hover(|jump| jump.bg(rgb(0x3A3660)))
                    .shadow(vec![shadow()])
                    .text_color(rgb(style::TITLE))
                    .cursor_pointer()
                    .tooltip(tip(t("room.latest")))
                    .child(icon(IconName::ArrowDownToLine).size(px(18.)))
                    .on_click(cx.listener(|this, _, _, cx| this.jump(cx)))
            }))
    }
}
