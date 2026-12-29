//! A room's notes in a pane beside the conversation: the markdown rendered like
//! messages, an edit mode on the raw text with a formatting bar, saved whole
//! against the revision the edit started from. Whichever provider keeps the
//! notes hands in its own load and save.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{InputEvent, TextDecoration, Textarea, TextareaState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::notes::{CONFLICT, Change, Live, Notes, STRUCTURE, remote_change};
use rv_core::provider::Chat;
use rv_core::session::Session;
use rv_desktop::i18n::{t, tf};

use crate::chat::ChatPage;
use crate::format::{self, Marks, byte_at, char_at};
use crate::markdown_view::{BODY, Texts};
use crate::panels;
use crate::rich::Body;
use crate::rows::short_time;
use crate::style::{self, fs, readable};
use crate::ui::{self, Tasks};

const LIVE_TICK: Duration = Duration::from_millis(250);
const STAMP_TICK: Duration = Duration::from_secs(2);
const SAVE_AFTER: Duration = Duration::from_secs(1);
const READ_AGAIN: Duration = Duration::from_millis(750);
const READ_ANYWAY: Duration = Duration::from_secs(15);
const CURSOR_KEPT: Duration = Duration::from_secs(15);
const CURSOR_COLOR: u32 = 0x3584E4;

type Answer = Pin<Box<dyn Future<Output = Result<Notes, String>> + Send>>;

/// How one provider reads and writes a room's notes.
struct Source {
    live: Option<Live>,
    load: Box<dyn Fn() -> Answer>,
    /// The whole markdown and the revision it replaces.
    save: Box<dyn Fn(String, String) -> Answer>,
    /// Changes when the notes may have changed elsewhere; polled while shown.
    stamp: Box<dyn Fn() -> Option<String>>,
}

/// A Vibez room's notes page.
fn native_notes(session: &Arc<NativeSession>, rid: &str) -> Source {
    let (loaded, load_room) = (session.clone(), rid.to_owned());
    let (saved, save_room) = (session.clone(), rid.to_owned());
    let (stamped, stamp_room) = (session.clone(), rid.to_owned());
    Source {
        live: None,
        load: Box::new(move || {
            let (session, room) = (loaded.clone(), load_room.clone());
            Box::pin(async move { session.room_notes(&room).await.map_err(|e| e.code().to_owned()) })
        }),
        save: Box::new(move |markdown, revision| {
            let (session, room) = (saved.clone(), save_room.clone());
            Box::pin(async move {
                session.save_room_notes(&room, &markdown, &revision).await.map_err(|e| e.code().to_owned())
            })
        }),
        // A save publishes the room: its revision moves.
        stamp: Box::new(move || {
            stamped.store.rooms().ok()?.into_iter().find(|room| room.id == stamp_room).map(|room| room.revision)
        }),
    }
}

/// A Slack canvas or a Teams chat's notes page.
fn session_notes(session: &Arc<Session>, rid: &str) -> Source {
    let (loaded, load_room) = (session.clone(), rid.to_owned());
    let (saved, save_room) = (session.clone(), rid.to_owned());
    let code = |e: rv_core::rest::RestError| e.error.unwrap_or(e.message);
    Source {
        live: session.live_notes(rid),
        load: Box::new(move || {
            let (session, room) = (loaded.clone(), load_room.clone());
            Box::pin(async move { session.room_notes(&room).await.map_err(code) })
        }),
        save: Box::new(move |markdown, revision| {
            let (session, room) = (saved.clone(), save_room.clone());
            Box::pin(async move { session.save_room_notes(&room, &markdown, &revision).await.map_err(code) })
        }),
        stamp: Box::new(|| None),
    }
}

/// An edit left unsaved when the pane closed: its text and the revision it replaces.
#[derive(Debug, Clone)]
struct Draft {
    text: String,
    revision: String,
}

/// Where someone else writes, by name, in characters.
type Position = (String, usize);

struct Closed;

struct NotesPane {
    source: Source,
    chat: Chat,
    title: SharedString,
    current: Notes,
    shown: Vec<Body>,
    stamp: Option<String>,
    /// The first answer is still on its way.
    waiting: bool,
    failed: bool,
    editing: bool,
    busy: bool,
    /// Nothing is saved by itself until the person saves.
    paused: bool,
    dirty: Option<Instant>,
    last_read: Instant,
    positions: Vec<Position>,
    /// What a save replaces: the revision the edit started from, moved only
    /// when a refused save has told the person about the newer one.
    base: String,
    adopt_revision: bool,
    field: Entity<TextareaState>,
    /// The field's text as this pane last put or saw it.
    known: String,
    scroll: ScrollHandle,
    _tick: Task<()>,
}

impl EventEmitter<Closed> for NotesPane {}

/// Where a character at `offset` stands once `change` is made before it.
fn moved(offset: usize, change: &Change) -> usize {
    let (start, end) = (change.start as usize, change.end as usize);
    if offset <= start {
        offset
    } else if offset >= end {
        offset - (end - start) + change.text.chars().count()
    } else {
        start
    }
}

fn applied(text: &str, change: &Change) -> String {
    let (start, end) = (byte_at(text, change.start as usize), byte_at(text, change.end as usize));
    format!("{}{}{}", &text[..start], change.text, &text[end..])
}

/// The line and the column, from 1, of a character.
fn line_of(text: &str, offset: usize) -> (usize, usize) {
    let before = &text[..byte_at(text, offset)];
    let line = before.rfind('\n').map_or(before, |at| &before[at + 1..]);
    (before.matches('\n').count() + 1, line.chars().count() + 1)
}

fn edited(notes: &Notes) -> Option<String> {
    let (name, at) = (notes.updated_by.as_deref()?, notes.updated_ms()?);
    Some(tf("notes.edited", &[("name", name), ("time", &short_time(at))]))
}

fn number(revision: &str) -> Option<i64> {
    revision.parse().ok()
}

impl NotesPane {
    fn new(
        chat: Chat,
        room: &str,
        source: Source,
        draft: Option<Draft>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| TextareaState::new(window, cx));
        cx.subscribe(&field, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.typed(cx);
            }
        })
        .detach();
        let period = if source.live.is_some() { LIVE_TICK } else { STAMP_TICK };
        let tick = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(period).await;
                if this.update_in(cx, NotesPane::tick).is_err() {
                    return;
                }
            }
        });
        let mut pane = NotesPane {
            title: format!("{} · {room}", t("notes.title")).into(),
            stamp: (source.stamp)(),
            source,
            chat,
            current: Notes::default(),
            shown: Vec::new(),
            waiting: true,
            failed: false,
            editing: false,
            busy: false,
            paused: false,
            dirty: None,
            last_read: Instant::now(),
            positions: Vec::new(),
            base: String::new(),
            adopt_revision: false,
            field,
            known: String::new(),
            scroll: ScrollHandle::new(),
            _tick: tick,
        };
        if let Some(draft) = draft {
            pane.edit_text(draft.text, draft.revision, window, cx);
            pane.paused = true;
        }
        pane.reload(true, window, cx);
        pane
    }

    fn is_live(&self) -> bool {
        self.source.live.is_some()
    }

    fn text(&self, cx: &App) -> String {
        self.field.read(cx).value().to_string()
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if text == self.known {
            return;
        }
        self.known = text;
        if self.editing && self.is_live() {
            self.dirty = Some(Instant::now());
        }
    }

    /// The edit in progress, for when the pane closes.
    fn draft(&self, cx: &App) -> Option<Draft> {
        if !self.editing {
            return None;
        }
        let text = self.text(cx);
        if self.is_live() && text == self.current.markdown && !self.busy {
            return None;
        }
        Some(Draft { text, revision: self.base.clone() })
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_live() {
            return self.live_tick(window, cx);
        }
        let stamp = (self.source.stamp)();
        if stamp != self.stamp {
            self.stamp = stamp;
            self.reload(false, window, cx);
        }
    }

    fn live_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = &self.source.live else { return };
        let state = live.updates.borrow().clone();
        if self.editing {
            let (text, at) = (self.known.clone(), self.field.read(cx).cursor());
            let cursor = i32::try_from(char_at(&text, at)).ok();
            live.cursor.send_if_modified(|position| std::mem::replace(position, cursor) != cursor);
            let last = text.chars().count();
            let positions: Vec<Position> = state
                .cursors
                .values()
                .filter(|cursor| cursor.seen.elapsed() < CURSOR_KEPT)
                .map(|cursor| (cursor.name.clone(), (cursor.offset.max(0) as usize).min(last)))
                .collect();
            if self.positions != positions {
                self.positions = positions;
                self.mark_positions(&text, last, cx);
                cx.notify();
            }
        }
        if self.busy || (self.editing && self.paused) {
            return;
        }
        let elapsed = self.last_read.elapsed();
        let behind = state.sequence > number(&self.current.revision).unwrap_or_default();
        if (behind && elapsed >= READ_AGAIN) || elapsed >= READ_ANYWAY {
            self.reload(false, window, cx);
        } else if self.editing && self.dirty.is_some_and(|at| at.elapsed() >= SAVE_AFTER) {
            self.commit(true, window, cx);
        }
    }

    /// The character each of the others writes at is coloured.
    fn mark_positions(&self, text: &str, last: usize, cx: &mut Context<Self>) {
        let look = HighlightStyle {
            background_color: Some(rgb(CURSOR_COLOR).into()),
            color: Some(white()),
            ..Default::default()
        };
        let mut marks: Vec<usize> =
            self.positions.iter().map(|(_, at)| if *at == last { at.saturating_sub(1) } else { *at }).collect();
        marks.sort_unstable();
        marks.dedup();
        let marks = marks
            .into_iter()
            .map(|at| TextDecoration::new(byte_at(text, at)..byte_at(text, at + 1), look))
            .filter(|mark| !mark.range.is_empty())
            .collect();
        self.field.update(cx, |field, cx| field.set_decorations(marks, cx));
    }

    /// Notes read or saved while editing: what others changed joins the text
    /// under the cursor, unless both changed the same passage.
    fn integrate(&mut self, notes: &Notes, base: &str, window: &mut Window, cx: &mut Context<Self>) {
        let local = self.text(cx);
        if local != notes.markdown && notes.markdown != base {
            let Some(change) = remote_change(base, &local, &notes.markdown) else {
                self.paused = true;
                self.base = notes.revision.clone();
                return ui::toast(t("notes.conflict"), window, cx);
            };
            let text = applied(&local, &change);
            self.known = text.clone();
            self.field.update(cx, |field, cx| {
                let range = field.selected_range();
                let place = |byte| byte_at(&text, moved(char_at(&local, byte), &change));
                let range = place(range.start)..place(range.end);
                field.set_value(text.clone(), window, cx);
                field.set_selected_range(range, cx);
            });
            self.positions.clear();
        }
        self.base = notes.revision.clone();
        if self.known == notes.markdown {
            self.dirty = None;
        }
    }

    fn reload(&mut self, first: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.busy |= self.is_live();
        self.last_read = Instant::now();
        cx.notify();
        cx.work_in(window, (self.source.load)(), move |this, answer, window, cx| {
            if this.is_live() {
                this.busy = false;
            }
            cx.notify();
            let notes = match answer {
                Ok(notes) => notes,
                Err(_) => {
                    if first && !this.editing {
                        (this.waiting, this.failed) = (false, true);
                    }
                    return;
                }
            };
            this.waiting = false;
            if this.is_live() {
                if number(&notes.revision) < number(&this.current.revision) {
                    return;
                }
                if this.editing && !this.paused {
                    let base = this.current.markdown.clone();
                    this.integrate(&notes, &base, window, cx);
                }
                if notes == this.current && !first && !this.adopt_revision {
                    return;
                }
            }
            if std::mem::take(&mut this.adopt_revision) {
                this.base = notes.revision.clone();
            }
            this.current = notes;
            if !this.editing {
                this.show(cx);
            }
        });
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = &self.source.live {
            let _ = live.cursor.send(None);
        }
        (self.editing, self.paused, self.failed, self.dirty) = (false, false, false, None);
        let text = &self.current.markdown;
        self.shown = if text.trim().is_empty() {
            Vec::new()
        } else {
            panels::said(None, Some(text), &self.chat.info().username, Some(&self.chat))
        };
        cx.notify();
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_text(self.current.markdown.clone(), self.current.revision.clone(), window, cx);
    }

    fn edit_text(&mut self, text: String, revision: String, window: &mut Window, cx: &mut Context<Self>) {
        (self.base, self.known) = (revision, text.clone());
        (self.editing, self.adopt_revision) = (true, false);
        self.positions.clear();
        self.field.update(cx, |field, cx| {
            field.set_value(text, window, cx);
            field.focus(window, cx);
        });
        cx.notify();
    }

    fn commit(&mut self, automatic: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = self.text(cx);
        (self.busy, self.dirty) = (true, None);
        cx.notify();
        let answer = (self.source.save)(text.clone(), self.base.clone());
        cx.work_in(window, answer, move |this, answer, window, cx| {
            this.busy = false;
            cx.notify();
            match answer {
                Ok(notes) => {
                    this.paused = false;
                    if this.is_live() {
                        this.integrate(&notes, &text, window, cx);
                    }
                    this.current = notes;
                    this.stamp = (this.source.stamp)();
                    if !automatic && this.dirty.is_none() && !this.paused {
                        this.show(cx);
                    }
                }
                Err(code) if code == CONFLICT => {
                    if automatic {
                        this.dirty = Some(Instant::now());
                    } else {
                        ui::toast(t("notes.conflict"), window, cx);
                        (this.paused, this.adopt_revision) = (true, true);
                    }
                    this.reload(false, window, cx);
                }
                Err(code) => {
                    this.paused = true;
                    ui::toast(t(if code == STRUCTURE { "notes.structure" } else { "notes.save_failed" }), window, cx);
                }
            }
        });
    }

    /// Who saved last, or while editing together who writes where.
    fn footer(&self) -> Option<String> {
        if !self.editing || !self.is_live() {
            return edited(&self.current);
        }
        let mut parts = vec![t(if self.paused { "notes.paused" } else { "notes.live" }).to_owned()];
        for (name, at) in &self.positions {
            let (line, column) = line_of(&self.known, *at);
            parts.push(format!("{name} ({line}:{column})"));
        }
        Some(parts.join("  ·  "))
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let cancel = t(if self.is_live() { "notes.discard" } else { "notes.cancel" });
        div()
            .flex_none()
            .h(px(56.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(rgb(style::LINE))
            .child(
                ui::icon_button("notes-close", IconName::X, t("notes.close"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
            )
            .when(self.editing, |bar| {
                bar.child(Button::new("notes-cancel").label(cancel).disabled(self.busy).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.show(cx);
                    },
                )))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_center()
                    .text_size(fs(15.))
                    .font_weight(style::BOLD)
                    .child(readable(self.title.clone())),
            )
            .when(!self.editing && !self.waiting && self.current.editable, |bar| {
                bar.child(
                    Button::new("notes-edit")
                        .label(t("notes.edit"))
                        .on_click(cx.listener(|this, _, window, cx| this.edit(window, cx))),
                )
            })
            .when(self.editing, |bar| {
                bar.child(
                    Button::new("notes-save")
                        .primary()
                        .label(t("notes.save"))
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, window, cx| this.commit(false, window, cx))),
                )
            })
    }

    fn body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let centre = || div().flex_1().min_h_0().flex().items_center().justify_center();
        let words = |key: &str| div().flex_1().min_h_0().px(px(16.)).py(px(24.)).child(panels::centered(t(key)));
        if self.editing {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(div().flex_none().py(px(4.)).child(format::toolbar(&self.field, Marks::Notes)))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .p(px(6.))
                        .font_family(style::mono())
                        .text_size(fs(14.))
                        .child(Textarea::new(&self.field).appearance(false).h_full().aria_label(t("notes.title"))),
                )
                .into_any_element();
        }
        if self.waiting {
            return centre().child(Spinner::new()).into_any_element();
        }
        if self.failed {
            return words("notes.load_failed").into_any_element();
        }
        if self.shown.is_empty() {
            return words("notes.empty").into_any_element();
        }
        let texts = Texts::loose("notes", Some(self.chat.clone())).bodies(&self.shown, BODY, window, cx);
        let content = div().px(px(16.)).py(px(12.)).flex().flex_col().gap(px(4.)).children(texts);
        panels::scroll("notes-text", &self.scroll, content).into_any_element()
    }
}

impl Render for NotesPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(style::WINDOW))
            .border_l_1()
            .border_color(rgb(style::LINE))
            .child(self.header(cx))
            .child(self.body(window, cx))
            .children(self.footer().map(|line| {
                div()
                    .flex_none()
                    .px(px(12.))
                    .py(px(6.))
                    .text_size(fs(12.))
                    .text_color(rgb(style::MUTED))
                    .child(readable(line))
            }))
    }
}

struct Open {
    pane: Entity<NotesPane>,
    account: String,
    rid: String,
}

/// The pane open beside the room, and the edits left unsaved in those closed,
/// per account and room, offered back when they reopen.
#[derive(Default)]
pub struct State {
    open: Option<Open>,
    drafts: HashMap<(String, String), Draft>,
}

impl ChatPage {
    pub fn notes_shown(&self) -> bool {
        self.notes.open.is_some()
    }

    /// The open room keeps notes.
    pub fn notes_available(&self) -> bool {
        let Some(open) = &self.current else { return false };
        match &self.chat {
            Some(Chat::Legacy(session)) => session.notes_available(&open.rid),
            Some(Chat::Native(session)) => session.notes_available(&open.rid),
            _ => false,
        }
    }

    /// The header's notes button: opens the pane, or closes it, each a new
    /// state back and forward can return from.
    pub fn open_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes_shown() {
            return self.close_notes(cx);
        }
        let (Some(account), Some(rid)) = (self.account_key(), self.current_rid()) else { return };
        self.show_notes_state(true, window, cx);
        if self.notes_shown() {
            self.push_history(account, rid, true);
        }
    }

    fn close_notes(&mut self, cx: &mut Context<Self>) {
        let open = self.notes.open.as_ref().map(|open| (open.account.clone(), open.rid.clone()));
        self.hide_notes(cx);
        if let Some((account, rid)) = open {
            self.push_history(account, rid, false);
        }
    }

    /// Shown or hidden, as back and forward left them: no new entry.
    pub fn show_notes_state(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !open {
            return self.hide_notes(cx);
        }
        if self.notes_shown() || !self.notes_available() {
            return;
        }
        let (Some(chat), Some(account), Some(rid)) = (self.chat.clone(), self.account_key(), self.current_rid()) else {
            return;
        };
        let source = match &chat {
            Chat::Native(session) => native_notes(session, &rid),
            Chat::Legacy(session) => session_notes(session, &rid),
            Chat::WhatsApp(_) => return,
        };
        let draft = self.notes.drafts.remove(&(account.clone(), rid.clone()));
        let name = self.current_name();
        let pane = cx.new(|cx| NotesPane::new(chat, &name, source, draft, window, cx));
        cx.subscribe(&pane, |this, _, _: &Closed, cx| this.close_notes(cx)).detach();
        self.notes.open = Some(Open { pane, account, rid });
        cx.notify();
    }

    /// Closes the pane, keeping an edit in progress for when it reopens.
    pub fn hide_notes(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.notes.open.take() else { return };
        if let Some(draft) = open.pane.read(cx).draft(cx) {
            self.notes.drafts.insert((open.account, open.rid), draft);
        }
        cx.notify();
    }

    /// Another room opened: the notes do not follow, and the list comes back.
    pub fn leave_notes_of_another_room(&mut self, rid: &str, cx: &mut Context<Self>) {
        if self.notes.open.as_ref().is_some_and(|open| open.rid != rid) {
            self.hide_notes(cx);
        }
    }

    pub fn notes_pane(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<AnyElement> {
        Some(self.notes.open.as_ref()?.pane.clone().into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn merged(base: &str, local: &str, remote: &str) -> Option<String> {
        Some(applied(local, &remote_change(base, local, remote)?))
    }

    #[test]
    fn concurrent_edits_to_separate_passages_keep_unicode_positions() {
        let base = "🫖 Café\n2. Milk";
        let local = "🫖 Café noir\n2. Milk";
        let remote = "🫖 Café\n2. Lait";
        let both = Some("🫖 Café noir\n2. Lait".to_owned());
        assert_eq!(merged(base, local, remote), both);
        assert_eq!(merged(base, remote, local), both);
        assert_eq!(merged(base, base, ""), Some(String::new()));
    }

    #[test]
    fn a_save_response_preserves_later_keystrokes_and_stops_on_conflicts() {
        let sent = "new text";
        assert_eq!(merged(sent, "new text here", "New text"), Some("New text here".to_owned()));
        assert!(merged(sent, "edited text", "other text").is_none());
        assert!(merged(sent, "new text here", "new text there").is_none());
        assert!(merged("", "one", "two").is_none());
    }

    #[test]
    fn the_cursor_stays_where_it_was_in_the_words() {
        let change = Change { start: 2, end: 4, text: "abcd".into() };
        assert_eq!([0, 2, 3, 4, 9].map(|at| moved(at, &change)), [0, 2, 2, 6, 11]);
    }

    #[test]
    fn a_position_is_told_by_line_and_column() {
        assert_eq!(line_of("é🫖\nab", 0), (1, 1));
        assert_eq!(line_of("é🫖\nab", 2), (1, 3));
        assert_eq!(line_of("é🫖\nab", 4), (2, 2));
        assert_eq!(line_of("a", 99), (1, 2));
    }
}
