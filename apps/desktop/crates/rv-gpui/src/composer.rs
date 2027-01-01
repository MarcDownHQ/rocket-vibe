//! The message field of a room or a thread: what is typed, quoted, recorded
//! and staged there, and where it goes. `composer_view.rs` draws it,
//! `completion.rs` offers words.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use gpui_kit::component::WindowExt;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::provider::Chat;
use rv_core::session::Session;
use rv_core::store::MessageRow;
use rv_core::teams::translate;
use rv_core::whatsapp_session::WaSession;
use rv_desktop::i18n::{t, tf};
use rv_desktop::recorder::Recorder;

use crate::attach::{self, Picked};
use crate::cards;
use crate::completion::Completion;
use crate::composer_quotes;
use crate::format;
use crate::message_list::MessageList;
use crate::rich::Body;
use crate::rows::Kept;
use crate::scheduled::{Scheduler, SchedulerEvent};
use crate::social;
use crate::staged::Staged;
use crate::ui::{self, Tasks};

/// How long typing pauses before a draft is written.
const DRAFT_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

/// Files leaving the composer, each with its type.
#[derive(Clone)]
pub struct Outgoing {
    pub items: Vec<(Picked, String)>,
    pub caption: String,
    pub original: bool,
    /// My membership of a Vibez room as its composer was bound.
    pub membership: Option<String>,
}

pub enum ComposerEvent {
    Submit(String),
    /// Up in an empty field: my last message is edited.
    EditLast,
    Error(SharedString),
    SendFiles(Outgoing),
}

pub(crate) struct Reply {
    pub name: String,
    pub preview: String,
    /// Put before the text on send; empty when the message answered is named
    /// another way (Vibez).
    pub link: String,
}

/// Words the server told me alone.
pub(crate) struct Note {
    pub bodies: Vec<Body>,
    /// Its cards, as a message's.
    pub row: Option<(MessageRow, cards::Parsed)>,
    pub kept: Rc<Kept>,
}

/// Where what is typed is kept, and who is told I am typing.
enum Binding {
    None,
    Legacy {
        session: Arc<Session>,
        /// The room, or `room:thread`.
        key: String,
        edits: Rc<Cell<u64>>,
    },
    Native {
        session: Arc<NativeSession>,
        membership: Option<String>,
    },
    WhatsApp(Arc<WaSession>),
}

pub struct Composer {
    pub(crate) field: Entity<TextareaState>,
    pub(crate) formatting: bool,
    pub(crate) format_scroll: ScrollHandle,
    /// A Teams channel post's subject.
    pub(crate) subject: Entity<InputState>,
    /// The next message opens a Teams channel post.
    pub(crate) post: bool,
    pub(crate) chat: Option<Chat>,
    pub(crate) rid: String,
    thread: Option<String>,
    binding: Binding,
    pub(crate) draft_binding: Rc<()>,
    /// Files and recordings go here.
    pub(crate) files: bool,
    pub(crate) social: Option<social::Target>,
    pub(crate) reply: Option<Reply>,
    pub(crate) quotes: composer_quotes::State,
    pub(crate) note: Option<Note>,
    /// Where a private note's cards say what was pressed.
    pub note_rows: Entity<MessageList>,
    pub(crate) staged: Entity<Staged>,
    pub(crate) recorder: Option<Recorder>,
    pub(crate) completion: Completion,
    pub(crate) scheduler: Option<(Entity<Scheduler>, [Subscription; 2])>,
    /// The `/giphy` text the GIF picker already opened for.
    gif_draft: Option<String>,
    window: AnyWindowHandle,
    _keys: Subscription,
}

impl EventEmitter<ComposerEvent> for Composer {}

impl Drop for Composer {
    fn drop(&mut self) {
        if let Some(recorder) = self.recorder.take() {
            recorder.cancel();
        }
    }
}

impl Composer {
    pub fn new(list: &Entity<MessageList>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
                .placeholder(t("composer.placeholder"))
                .spell_checker(format::Dictionary)
        });
        cx.subscribe_in(&field, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { shift: false, .. } => this.submit(window, cx),
            InputEvent::Change => this.changed(window, cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
            _ => {}
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.mask_ordinary_quote(cx);
            }
        })
        .detach();
        let subject = cx.new(|cx| InputState::new(window, cx).placeholder(t("composer.subject")));
        cx.subscribe_in(&subject, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.focus(window, cx),
            InputEvent::Change => this.keep(cx),
            _ => {}
        })
        .detach();
        for focus in [field.read(cx).focus_handle(cx), subject.read(cx).focus_handle(cx)] {
            let list = list.downgrade();
            cx.on_focus(&focus, window, move |_, _, cx| {
                let _ = list.update(cx, MessageList::clear_selection);
            })
            .detach();
        }
        cx.observe_in(list, window, |this, list, window, cx| {
            if list.read(cx).has_selection() {
                if !this.field.read(cx).selected_range().is_empty() {
                    this.field.update(cx, |input, cx| input.unselect(window, cx));
                }
                if !this.subject.read(cx).selected_range().is_empty() {
                    this.subject.update(cx, |input, cx| input.unselect(window, cx));
                }
            }
        })
        .detach();
        let staged = cx.new(|_| Staged::default());
        cx.observe(&staged, |_, _, cx| cx.notify()).detach();
        let (weak, here) = (cx.weak_entity(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == here
                && weak.update(cx, |this, cx| this.key(&event.keystroke, window, cx)).unwrap_or(false)
            {
                cx.stop_propagation();
            }
        });
        Composer {
            field,
            formatting: rv_desktop::show_formatting(),
            format_scroll: ScrollHandle::new(),
            subject,
            post: false,
            chat: None,
            rid: String::new(),
            thread: None,
            binding: Binding::None,
            draft_binding: Rc::default(),
            files: false,
            social: None,
            reply: None,
            quotes: Default::default(),
            note: None,
            note_rows: cx.new(|cx| MessageList::new(None, cx)),
            staged,
            recorder: None,
            completion: Completion::default(),
            scheduler: None,
            gif_draft: None,
            window: here,
            _keys: keys,
        }
    }

    /// Escape closes the suggestions, or ends what an input method composes.
    pub fn keeps_escape(&self, cx: &App) -> bool {
        self.completion.is_open() || self.field.read(cx).is_composing()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.field.read(cx).focus_handle(cx).is_focused(window)
    }

    /// A key on its way to the field; true when it is ours.
    fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let field = self.field.read(cx);
        if !field.focus_handle(cx).is_focused(window) || field.is_composing() || window.has_active_dialog(cx) {
            return false;
        }
        if let Some(format) = format::shortcut(stroke, cx) {
            format::apply(&self.field, format, window, cx);
            return true;
        }
        let bare = !stroke.modifiers.modified();
        let empty = self.field.read(cx).value().is_empty();
        match stroke.key.as_str() {
            "up" | "down" if bare && self.completion.is_open() => self.completion.step(stroke.key == "down"),
            "enter" | "tab" if bare && self.completion.is_open() => self.accept(None, window, cx),
            "tab" if bare => window.focus_next(cx),
            "tab" if stroke.modifiers == Modifiers::shift() => window.focus_prev(cx),
            "escape" if self.completion.is_open() => self.completion.close(),
            "up" if bare && empty => cx.emit(ComposerEvent::EditLast),
            "enter" if stroke.modifiers == Modifiers::shift() => {
                return format::continue_list(&self.field, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The room, or the thread of it, the next message goes to: its draft
    /// comes back, and is kept as it changes.
    pub fn bind(&mut self, chat: &Chat, rid: &str, thread: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.unbind(cx);
        self.chat = Some(chat.clone());
        self.rid = rid.to_owned();
        self.thread = thread.map(str::to_owned);
        self.forget_quote();
        self.forget_quote();
        self.reply = None;
        self.note_rows.update(cx, |rows, cx| rows.set_chat(Some(chat.clone()), cx));
        let key = match thread {
            Some(root) => format!("{rid}:{root}"),
            None => rid.to_owned(),
        };
        // Two servers can give their rooms the same id.
        let info = chat.info();
        let place = format!("{} {} {key}", info.base_url, info.user_id);
        self.staged.update(cx, |staged, cx| staged.switch(&place, cx));
        let draft = match chat {
            Chat::Legacy(session) => {
                self.load_commands(session, rid, cx);
                let draft = session.store.draft(&key).unwrap_or_default();
                self.post = session.info.teams.is_some() && thread.is_none() && translate::is_channel(rid);
                self.binding = Binding::Legacy { session: session.clone(), key, edits: Rc::default() };
                draft
            }
            // A private room's words are sealed by the room itself.
            Chat::Native(session) if session.store.room_encrypted(rid).unwrap_or(true) => String::new(),
            Chat::Native(session) => {
                let state = session.store.read_state(rid).ok().flatten();
                let membership = state.and_then(|state| state.membership_version);
                let since = membership.as_deref();
                let draft = match thread {
                    Some(root) => session.store.thread_draft_from_membership(rid, root, since),
                    None => session.store.draft_from_membership(rid, since),
                };
                self.binding = Binding::Native { session: session.clone(), membership };
                draft.unwrap_or_default()
            }
            Chat::WhatsApp(session) => {
                self.binding = Binding::WhatsApp(session.clone());
                session.draft(rid)
            }
        };
        self.refresh_offers(cx);
        let (title, body) =
            if self.post { translate::outgoing_post(rid, thread, &draft) } else { (None, draft.as_str()) };
        self.subject.update(cx, |field, cx| field.set_value(title.unwrap_or_default().to_owned(), window, cx));
        self.fill(body, window, cx);
    }

    /// Nothing typed from now on is kept or announced anywhere.
    pub fn unbind(&mut self, cx: &mut Context<Self>) {
        self.binding = Binding::None;
        self.draft_binding = Rc::default();
        self.post = false;
        self.files = false;
        self.social = None;
        self.scheduler = None;
        self.gif_draft = None;
        self.note = None;
        self.completion.reset();
        cx.notify();
    }

    /// What the room takes beside text, read again: a Vibez server may say so
    /// late, or change its mind.
    pub fn refresh_offers(&mut self, cx: &mut Context<Self>) {
        let (room, root) = (self.rid.clone(), self.thread.clone());
        let mut later = None;
        (self.files, self.social) = match &self.chat {
            Some(Chat::Legacy(session)) => {
                (true, Some(social::Target::Legacy { session: session.clone(), room: room.clone(), root }))
            }
            // Encrypted files and voice messages; nothing else enters a private room.
            Some(Chat::Native(session)) if session.store.room_encrypted(&room).unwrap_or(true) => {
                (self.quotes.files_available(), None)
            }
            Some(Chat::Native(session)) => {
                later = Some(session.clone()).filter(|session| session.can_schedule(&room));
                let files = session.supported_features().iter().any(|feature| feature == "uploads");
                (files, Some(social::Target::Native { session: session.clone(), room: room.clone(), root }))
            }
            Some(Chat::WhatsApp(_)) => (true, None),
            None => (false, None),
        };
        self.social = self.social.take().filter(social::Target::offered);
        let root = self.thread.as_deref();
        match later {
            None => self.scheduler = None,
            Some(session)
                if self.scheduler.as_ref().is_none_or(|(now, _)| !now.read(cx).serves(&session, &room, root)) =>
            {
                let scheduler = cx.new(|cx| Scheduler::new(session, &room, root, cx));
                let watched = [
                    cx.observe(&scheduler, |_, _, cx| cx.notify()),
                    cx.subscribe(&scheduler, |this, _, event: &SchedulerEvent, cx| this.scheduled(event, cx)),
                ];
                self.scheduler = Some((scheduler, watched));
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.field.update(cx, |field, cx| field.focus(window, cx));
    }

    /// The room or thread typed to, whatever the account.
    pub fn place(&self, cx: &App) -> String {
        self.staged.read(cx).place().to_owned()
    }

    pub fn text(&self, cx: &App) -> String {
        self.field.read(cx).value().to_string()
    }

    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.fill(text, window, cx);
        self.changed(window, cx);
    }

    /// Shows a text nobody typed.
    fn fill(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.completion.close();
        self.field.update(cx, |field, cx| {
            field.set_value(text.to_owned(), window, cx);
            field.set_selected_range(text.len()..text.len(), cx);
        });
        format::restyle(&self.field, cx);
        cx.notify();
    }

    fn with_subject(&self, body: String, cx: &App) -> String {
        let title = self.subject.read(cx).value();
        if title.trim().is_empty() { body } else { translate::post_draft(&title, &body) }
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        format::restyle(&self.field, cx);
        self.keep(cx);
        self.update_completion(cx);
        let text = self.text(cx);
        if !is_giphy(&text) {
            self.gif_draft = None;
        } else if self.gif_draft.as_ref() != Some(&text) && self.field.read(cx).focus_handle(cx).is_focused(window) {
            cx.defer_in(window, |this, window, cx| {
                this.open_gifs(window, cx);
            });
        }
        cx.notify();
    }

    /// Writes the draft, and tells the room whether I am typing.
    fn keep(&mut self, cx: &mut Context<Self>) {
        let text = self.with_subject(self.text(cx), cx);
        let typing = !text.trim().is_empty();
        let rid = self.rid.clone();
        match &self.binding {
            Binding::None => self.save_private_draft(text),
            Binding::Legacy { session, key, edits } => {
                session.set_typing(&rid, typing);
                edits.set(edits.get() + 1);
                let (edit, edits, key, store) = (edits.get(), edits.clone(), key.clone(), session.store.clone());
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(DRAFT_DELAY).await;
                    if edits.get() == edit {
                        store.write(|w| w.set_draft(&key, &text));
                    }
                })
                .detach();
            }
            Binding::Native { session, membership } => {
                let since = membership.as_deref();
                let _ = match &self.thread {
                    Some(root) => session.store.set_thread_draft_from_membership(&rid, root, &text, since),
                    None => session.store.set_draft_from_membership(&rid, &text, since),
                };
                let (session, root, membership) = (session.clone(), self.thread.clone(), membership.clone());
                ui::fire(async move {
                    session.set_typing_from_membership(&rid, root.as_deref(), typing, membership.as_deref()).await
                });
            }
            Binding::WhatsApp(session) => {
                session.set_draft(&rid, &text);
                session.set_typing(&rid, typing);
            }
        }
    }

    /// Arms a reply: the bar shows who and what, the send carries the quote.
    /// A text that could not leave comes back, unless something else was typed.
    pub fn put_back(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.text(cx).is_empty() {
            self.set_text(text, window, cx);
        }
    }

    pub fn set_reply(&mut self, name: &str, preview: &str, link: String, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_quote();
        self.reply = Some(Reply { name: name.to_owned(), preview: preview.to_owned(), link });
        self.focus(window, cx);
        cx.notify();
    }

    /// The words of the reply under way change; what it answers does not.
    pub(crate) fn show_reply(&mut self, name: &str, preview: &str, cx: &mut Context<Self>) {
        if let Some(reply) = &mut self.reply {
            reply.name = name.to_owned();
            reply.preview = preview.to_owned();
            cx.notify();
        }
    }

    pub fn clear_reply(&mut self, cx: &mut Context<Self>) {
        self.forget_quote();
        self.reply = None;
        cx.notify();
    }

    /// The answer to a private message goes with words alone.
    pub(crate) fn takes_files(&self) -> bool {
        self.files && !self.quotes.answers_elsewhere()
    }

    /// Files waiting above the field for their caption.
    pub fn stage(&mut self, picked: Vec<Picked>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.takes_files() || picked.is_empty() {
            return;
        }
        self.staged.update(cx, |staged, cx| staged.add(picked, cx));
        self.focus(window, cx);
    }

    /// Files that took a while to come (a chooser, a picture written to disk)
    /// join the room or thread they were meant for, even if another is open.
    pub(crate) fn stage_in(&mut self, place: &str, picked: Vec<Picked>, window: &mut Window, cx: &mut Context<Self>) {
        if self.staged.read(cx).place() == place {
            return self.stage(picked, window, cx);
        }
        self.staged.update(cx, |staged, cx| staged.add_to(place, picked, cx));
    }

    /// Files or a picture on the clipboard become attachments, not text.
    pub(crate) fn paste(&mut self, clipboard: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let entries = clipboard.entries();
        let paths: Vec<_> = entries
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::ExternalPaths(paths) => Some(paths.paths()),
                _ => None,
            })
            .flatten()
            .cloned()
            .collect();
        let mut picked = attach::from_paths(&paths);
        if picked.is_empty() {
            picked = attach::from_uris(&clipboard.text().unwrap_or_default());
        }
        if !picked.is_empty() {
            self.stage(picked, window, cx);
            return true;
        }
        #[cfg(target_os = "linux")]
        if let Some(text) = clipboard.text().filter(|text| self.takes_files() && attach::only_paths(text)) {
            self.paste_files(Some(text), window, cx);
            return true;
        }
        if clipboard.text().is_some_and(|text| !text.is_empty()) {
            return false;
        }
        let picture = entries.iter().find_map(|entry| match entry {
            ClipboardEntry::Image(picture) => Some(picture.clone()),
            _ => None,
        });
        let Some(picture) = picture else { return false };
        let place = self.place(cx);
        cx.work_in(
            window,
            async move { tokio::task::spawn_blocking(move || attach::save_picture(&picture)).await.ok().flatten() },
            move |this, saved, window, cx| match saved {
                Some(saved) => this.stage_in(&place, vec![saved], window, cx),
                None => cx.emit(ComposerEvent::Error(t("upload.failed").into())),
            },
        );
        true
    }

    /// The clipboard's files, where the toolkit sees none; else the words it has.
    #[cfg(target_os = "linux")]
    pub(crate) fn paste_files(&mut self, words: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.place(cx);
        cx.work_in(window, crate::clipboard::files(), move |this, paths, window, cx| {
            let picked = attach::from_paths(&paths);
            match words {
                _ if !picked.is_empty() => this.stage_in(&place, picked, window, cx),
                Some(words) if this.place(cx) == place => {
                    this.field.update(cx, |field, cx| field.insert(words, window, cx));
                }
                _ => {}
            }
        });
    }

    /// A message only I see, above the field, with its cards.
    pub fn show_private(
        &mut self,
        text: &str,
        attachments: Option<&str>,
        post_id: Option<&str>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chat = self.chat.as_ref();
        let bodies = if text.trim().is_empty() { Vec::new() } else { crate::rows::rendered(chat, None, Some(text)) };
        let row = attachments.map(|attachments| {
            let row = MessageRow {
                id: post_id.unwrap_or_default().to_owned(),
                rid: self.rid.clone(),
                attachments: Some(attachments.to_owned()),
                ..Default::default()
            };
            let parsed = cards::Parsed::of(&row, chat);
            (row, parsed)
        });
        self.note = Some(Note { bodies, row, kept: Rc::default() });
        cx.notify();
    }

    /// Whether "Send later" shows: with text in the field and nothing staged,
    /// quoted or recording, as the server keeps text only.
    pub(crate) fn can_send_later(&self, cx: &App) -> bool {
        self.scheduler.is_some()
            && self.reply.is_none()
            && self.recorder.is_none()
            && self.staged.read(cx).is_empty()
            && !self.text(cx).trim().is_empty()
    }

    pub(crate) fn schedule(&mut self, at: DateTime<Utc>, cx: &mut Context<Self>) {
        if !self.can_send_later(cx) {
            return;
        }
        let text = self.text(cx);
        self.completion.close();
        if let Some((scheduler, _)) = &self.scheduler {
            scheduler.update(cx, |scheduler, cx| scheduler.schedule(text, at, cx));
        }
        cx.notify();
    }

    fn scheduled(&mut self, event: &SchedulerEvent, cx: &mut Context<Self>) {
        match event {
            SchedulerEvent::Report(text) => cx.emit(ComposerEvent::Error(text.clone())),
            SchedulerEvent::Scheduled(sent) => {
                let (window, sent, this) = (self.window, sent.clone(), cx.weak_entity());
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        this.update(cx, |this, cx| {
                            if this.text(cx) == sent {
                                this.set_text("", window, cx);
                            }
                        })
                    });
                });
            }
        }
    }

    /// The scheduled messages, read again: a thread left may have added one.
    pub fn refresh_scheduled(&self, cx: &mut App) {
        if let Some((scheduler, _)) = &self.scheduler {
            scheduler.update(cx, |scheduler, cx| scheduler.refresh(cx));
        }
    }

    pub(crate) fn start_recording(&mut self, cx: &mut Context<Self>) {
        if !self.takes_files() || self.recorder.is_some() {
            return;
        }
        match Recorder::start() {
            Ok(recorder) => {
                self.recorder = Some(recorder);
                self.watch_recording(cx);
            }
            Err(error) => cx.emit(ComposerEvent::Error(tf("voice.failed", &[("error", &error)]).into())),
        }
        cx.notify();
    }

    fn watch_recording(&mut self, cx: &mut Context<Self>) {
        cx.later(250, |this, cx| {
            let Some(recorder) = &this.recorder else { return };
            if let Some(failure) = recorder.failure() {
                this.cancel_recording(cx);
                cx.emit(ComposerEvent::Error(tf("voice.failed", &[("error", &failure)]).into()));
                return;
            }
            cx.notify();
            this.watch_recording(cx);
        });
    }

    pub(crate) fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        if let Some(recorder) = self.recorder.take() {
            recorder.cancel();
        }
        cx.notify();
    }

    /// The recording joins the files waiting to go, where it can be listened
    /// to and captioned.
    pub(crate) fn finish_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recorder) = self.recorder.take() else { return };
        let place = self.place(cx);
        cx.work_in(
            window,
            async move { tokio::task::spawn_blocking(move || recorder.finish()).await.ok().flatten() },
            move |this, path, window, cx| match path {
                Some(path) => {
                    let now = chrono::Local::now().format("%Y%m%d-%H%M%S");
                    let name = format!("{}-{now}.ogg", t("voice.file_name"));
                    this.stage_in(&place, vec![Picked { path, name, temporary: true }], window, cx);
                }
                None => cx.emit(ComposerEvent::Error(t("voice.empty").into())),
            },
        );
        cx.notify();
    }

    /// `/giphy words` opens the GIF picker on those words.
    fn open_gifs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let text = self.text(cx);
        if !is_giphy(&text) || self.reply.is_some() || !self.staged.read(cx).is_empty() {
            return false;
        }
        let Some(target) = self.social.clone().filter(social::Target::supports_gifs) else { return false };
        let query = rv_core::commands::split(&text).map(|(_, query)| query.to_owned()).unwrap_or_default();
        self.gif_draft = Some(text.clone());
        self.completion.close();
        let (this, rid) = (cx.weak_entity(), self.rid.clone());
        let sent = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if this.rid == rid && this.text(cx) == text {
                    this.set_text("", window, cx);
                }
            });
        };
        social::gif_gallery(target, &query, Some(Rc::new(sent)), window, cx);
        cx.notify();
        true
    }

    pub(crate) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quote_pending() {
            return;
        }
        if self.open_gifs(window, cx) {
            return;
        }
        let text = self.text(cx);
        let files = !self.staged.read(cx).is_empty();
        // A Vibez reply may stand without a word.
        let quoting = self.reply.as_ref().is_some_and(|reply| reply.link.is_empty());
        if text.trim().is_empty() && !files && !quoting {
            return;
        }
        self.completion.close();
        if self.offer_file(&text, window, cx) {
            return;
        }
        let text = match self.reply.take_if(|reply| !reply.link.is_empty()) {
            Some(reply) => rv_core::actions::quote(&reply.link, text.trim()),
            None => text,
        };
        let text = self.with_subject(text, cx);
        self.subject.update(cx, |subject, cx| subject.set_value("", window, cx));
        self.set_text("", window, cx);
        if !files {
            return cx.emit(ComposerEvent::Submit(text));
        }
        let (items, original) = self.staged.update(cx, |staged, cx| staged.take(cx));
        let membership = match &self.binding {
            Binding::Native { membership, .. } => membership.clone(),
            _ => None,
        };
        cx.emit(ComposerEvent::SendFiles(Outgoing { items, caption: text, original, membership }));
    }

    /// Whether `text` is over the server's limit: a dialog then offers it as a
    /// text file, and the draft stays until that is chosen.
    fn offer_file(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Binding::Legacy { session, .. } = &self.binding else { return false };
        let sent = match &self.reply {
            Some(reply) => rv_core::actions::quote(&reply.link, text.trim()),
            None => text.to_owned(),
        };
        let Some(limit) = session.too_long(&self.rid, &sent) else { return false };
        let (this, rid, text) = (cx.weak_entity(), self.rid.clone(), text.to_owned());
        let send = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if this.rid != rid || this.text(cx) != text {
                    return;
                }
                let (links, words) = rv_core::long_text::split(&text);
                let Some(file) = attach::save_text(words) else {
                    return cx.emit(ComposerEvent::Error(t("upload.failed").into()));
                };
                this.staged.update(cx, |staged, cx| staged.add_first(file, cx));
                this.set_text(links.unwrap_or_default(), window, cx);
                this.submit(window, cx);
            });
        };
        attach::offer_file(limit, send, window, cx);
        true
    }
}

fn is_giphy(text: &str) -> bool {
    rv_core::commands::split(text).is_some_and(|(name, _)| name.eq_ignore_ascii_case("giphy"))
}
