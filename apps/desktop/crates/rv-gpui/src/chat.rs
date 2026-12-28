//! The chat page of the account on screen: its room list, the open room, its
//! thread and its notes. Each provider's own part is in `chat_*.rs`.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::*;
use rv_core::context::Window as History;
use rv_core::live::Presence;
use rv_core::native::NativeSession;
use rv_core::provider::Chat;
use rv_core::session::{Connection, Session};
use rv_core::store::{Change, MessageRow, RoomRow};
use rv_core::sync::HISTORY_PAGE;
use rv_core::whatsapp_session::WaSession;
use rv_desktop::i18n::{t, tf};
use rv_desktop::on_tokio;

use crate::composer::{Composer, ComposerEvent};
use crate::message_list::{ListEvent, MessageList};
use crate::rows::RowEvent;
use crate::sidebar::RoomItem;
use crate::thread::ThreadPage;
use crate::thread_inbox::{InboxEvent, ThreadInbox};
use crate::ui::{self, Tasks};
use crate::{chat_crypto, chat_native, chat_voice, chat_whatsapp, notes};

/// What the page tells its window.
pub enum PageEvent {
    Logout,
    /// The room's name, None when none is open.
    RoomChanged(Option<String>),
    /// How many rooms have something unread.
    Unread(usize),
    RoomOpened(String),
    /// Back or forward reached a room of another account (`supervisor::key`):
    /// the window switches to it and moves the cursor (`walked`).
    WalkAccount {
        account: String,
        at: usize,
        rid: String,
    },
    /// The user went somewhere by themselves: a link still opening gives up.
    UserNavigation,
    RoomsLoaded,
    /// The Activity view was asked for: the window, which holds every account, opens it.
    Activity,
}

#[derive(Debug, Clone)]
pub struct OpenRoom {
    pub rid: String,
    pub kind: String,
    pub name: String,
    pub read_only: bool,
    /// My roles grant `post-readonly` here (Rocket.Chat): read-only does not stop me.
    pub post_read_only: bool,
    pub encrypted: bool,
    pub avatar: Option<String>,
    pub slug: Option<String>,
    pub dm_other_uid: Option<String>,
}

impl OpenRoom {
    pub fn of(room: &RoomRow, native: bool) -> Self {
        OpenRoom {
            rid: room.rid.clone(),
            kind: room.kind.clone(),
            name: room.name.clone(),
            read_only: room.read_only,
            post_read_only: false,
            encrypted: room.encrypted,
            avatar: if native { room.avatar_etag.clone() } else { rv_core::media::room_avatar_path(room) },
            slug: room.slug.clone(),
            dm_other_uid: room.dm_other_uid.clone(),
        }
    }

    /// Read-only for me: the composers hide, writing actions go.
    pub fn locked(&self) -> bool {
        self.read_only && !self.post_read_only
    }
}

/// What fills the page beside the room list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Empty,
    Room,
    Voice,
}

/// A state back and forward return to: the account's key, the room, its notes open or not.
pub type HistoryEntry = (String, String, bool);

pub struct ChatPage {
    pub(crate) rail: Entity<crate::rail::Rail>,
    pub chat: Option<Chat>,
    pub list: Entity<MessageList>,
    pub composer: Entity<Composer>,
    pub thread: Option<Entity<ThreadPage>>,
    pub thread_inbox: Entity<ThreadInbox>,
    /// The account's threads show in place of its rooms.
    pub inbox_shown: bool,
    pub current: Option<OpenRoom>,
    pub rooms: Vec<RoomRow>,
    pub(crate) items: Vec<RoomItem>,
    pub(crate) rooms_state: ListState,
    /// Sections folded in the room list, remembered across launches.
    pub(crate) collapsed: Vec<String>,
    pub(crate) connection: Connection,
    pub(crate) own_presence: Option<Presence>,
    own_profile_revision: String,
    pub(crate) presence_busy: bool,
    /// Whether the open account administers its server, once asked (the account menu).
    pub(crate) administrator: Option<bool>,
    pub(crate) typing: Option<String>,
    pub(crate) callable: bool,
    pub(crate) stage: Stage,
    /// The window is too narrow for two panes.
    pub(crate) narrow: bool,
    /// On a narrow window: the room shows, not the list.
    pub(crate) content_shown: bool,
    pub limit: i64,
    pub loading: bool,
    pub has_older: bool,
    /// Old history around a message reached from elsewhere, shown instead of the local one.
    context: Option<History>,
    open_unread: bool,
    pub(crate) read_generation: u64,
    pub navigation_generation: u64,
    /// Rooms opened on any account (`supervisor::key`, rid), with their notes
    /// open or not, oldest first, and the position of the open one: mouse back
    /// and forward walk it.
    history: Vec<HistoryEntry>,
    history_at: usize,
    walking: bool,
    /// The room whose notes reopen once a walk to another account has opened it.
    notes_after_walk: Option<String>,
    pub(crate) native: chat_native::State,
    pub(crate) crypto: chat_crypto::State,
    pub(crate) whatsapp: chat_whatsapp::State,
    pub(crate) voice: chat_voice::State,
    pub(crate) notes: notes::State,
    /// The update card, at the foot of the room list.
    pub(crate) notice: Option<AnyView>,
    pub(crate) window: AnyWindowHandle,
}

impl EventEmitter<PageEvent> for ChatPage {}

impl ChatPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| MessageList::new(None, cx));
        let composer = cx.new(|cx| Composer::new(window, cx));
        let thread_inbox = cx.new(ThreadInbox::new);
        cx.subscribe_in(&list, window, |this, _, event: &RowEvent, window, cx| {
            this.row_event(event, false, window, cx);
        })
        .detach();
        cx.subscribe_in(&list, window, |this, _, event: &ListEvent, window, cx| match event {
            ListEvent::Top => this.older_page(cx).detach(),
            ListEvent::Bottom if this.context.is_some() => this.context_page(true, cx).detach(),
            ListEvent::Bottom => {}
            ListEvent::Visible if this.native_session().is_some() => this.schedule_native_read(window, cx),
            ListEvent::Visible => {}
            ListEvent::Latest => this.leave_context(cx),
        })
        .detach();
        cx.subscribe_in(&composer, window, |this, _, event: &ComposerEvent, window, cx| {
            this.composer_event(event, false, window, cx);
        })
        .detach();
        let notes = composer.read(cx).note_rows.clone();
        cx.subscribe_in(&notes, window, |this, _, event: &RowEvent, window, cx| {
            this.row_event(event, false, window, cx);
        })
        .detach();
        cx.subscribe_in(&thread_inbox, window, |this, _, event: &InboxEvent, window, cx| match event {
            InboxEvent::Shown(shown) => {
                this.inbox_shown = *shown;
                cx.notify();
            }
            InboxEvent::Open(rid, root) => this.open_inbox_thread(rid, root, window, cx),
            InboxEvent::Failed(error) => this.toast(error.clone(), cx),
            InboxEvent::Activity => this.open_teams_activity(window, cx),
        })
        .detach();
        let voice = chat_voice::State::default();
        let rail = cx.new(crate::rail::Rail::new);
        cx.observe(&rail, |_, _, cx| cx.notify()).detach();
        ChatPage {
            rail,
            chat: None,
            list,
            composer,
            thread: None,
            thread_inbox,
            inbox_shown: false,
            current: None,
            rooms: Vec::new(),
            items: Vec::new(),
            rooms_state: ListState::new(0, ListAlignment::Top, px(400.)),
            collapsed: Vec::new(),
            connection: Connection::Offline,
            own_presence: None,
            own_profile_revision: String::new(),
            presence_busy: false,
            administrator: None,
            typing: None,
            callable: false,
            stage: Stage::Empty,
            narrow: false,
            content_shown: false,
            limit: HISTORY_PAGE,
            loading: false,
            has_older: true,
            context: None,
            open_unread: false,
            read_generation: 0,
            navigation_generation: 0,
            history: Vec::new(),
            history_at: 0,
            walking: false,
            notes_after_walk: None,
            native: Default::default(),
            crypto: Default::default(),
            whatsapp: Default::default(),
            voice,
            notes: Default::default(),
            notice: None,
            window: window.window_handle(),
        }
    }

    pub fn session(&self) -> Option<Arc<Session>> {
        self.chat.as_ref()?.legacy().cloned()
    }

    pub fn native_session(&self) -> Option<Arc<NativeSession>> {
        self.chat.as_ref()?.native().cloned()
    }

    pub fn whatsapp_session(&self) -> Option<Arc<WaSession>> {
        self.chat.as_ref()?.whatsapp().cloned()
    }

    /// Whether `chat` is still the account on screen.
    pub fn shows(&self, chat: &Chat) -> bool {
        self.chat.as_ref().is_some_and(|now| now.same(chat))
    }

    pub fn shows_session(&self, session: &Arc<Session>) -> bool {
        self.session().is_some_and(|now| Arc::ptr_eq(&now, session))
    }

    pub fn shows_native(&self, session: &Arc<NativeSession>) -> bool {
        self.native_session().is_some_and(|now| Arc::ptr_eq(&now, session))
    }

    pub fn current_rid(&self) -> Option<String> {
        self.current.as_ref().map(|open| open.rid.clone())
    }

    pub fn current_name(&self) -> String {
        self.current.as_ref().map(|open| open.name.clone()).unwrap_or_default()
    }

    pub fn account_key(&self) -> Option<String> {
        self.chat.as_ref().map(|chat| rv_core::supervisor::key(chat.info()))
    }

    pub fn has_room(&self, rid: &str) -> bool {
        self.rooms.iter().any(|room| room.rid == rid)
    }

    /// Whether the open room is on screen (on a narrow window the list may be).
    pub fn shows_room(&self) -> bool {
        !self.narrow || self.content_shown
    }

    /// Shows a message at the window's edge a moment.
    pub fn toast(&self, text: impl Into<SharedString>, cx: &mut App) {
        let (window, text) = (self.window, text.into());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| ui::toast(text, window, cx));
        });
    }

    /// Runs with the page and its window, from a place that has only the page.
    pub fn in_window(
        &self,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let (window, page) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| page.update(cx, |page, cx| run(page, window, cx)));
        });
    }

    /// The list a row's event came from.
    pub fn list_of(&self, in_thread: bool, cx: &App) -> Entity<MessageList> {
        match (in_thread, &self.thread) {
            (true, Some(thread)) => thread.read(cx).list.clone(),
            _ => self.list.clone(),
        }
    }

    pub fn composer_of(&self, in_thread: bool, cx: &App) -> Entity<Composer> {
        match (in_thread, &self.thread) {
            (true, Some(thread)) => thread.read(cx).composer.clone(),
            _ => self.composer.clone(),
        }
    }

    /// Shows another account, or none.
    pub fn set_chat(&mut self, chat: Option<Chat>, window: &mut Window, cx: &mut Context<Self>) {
        self.navigation_generation += 1;
        self.read_generation += 1;
        self.administrator = None;
        self.presence_busy = false;
        self.own_presence = None;
        self.own_profile_revision.clear();
        self.close_native_crypto(cx);
        self.reset_native(cx);
        self.reset_voice(cx);
        // Leaving a WhatsApp account: it goes offline in the background.
        if let Some(previous) = self.whatsapp_session() {
            previous.set_available(false);
        }
        self.whatsapp = Default::default();
        self.collapsed = chat
            .as_ref()
            .map(|chat| {
                let account = rv_core::collapsed_sections::account(chat.info());
                rv_core::collapsed_sections::load(&rv_desktop::config_dir(), &account)
            })
            .unwrap_or_default();
        self.chat = chat.clone();
        self.current = None;
        self.thread = None;
        self.context = None;
        self.typing = None;
        self.inbox_shown = false;
        self.stage = Stage::Empty;
        self.loading = false;
        self.hide_notes(cx);
        self.list.update(cx, |list, cx| {
            list.clear(cx);
            list.set_chat(chat.clone(), cx);
        });
        self.thread_inbox.update(cx, |inbox, cx| inbox.set_source(chat.clone(), cx));
        // An account switched back to may be connected already: no change will say so.
        self.connection = match &chat {
            Some(Chat::Legacy(session)) => session.connection(),
            Some(Chat::Native(session)) => session.status().connection,
            Some(Chat::WhatsApp(_)) => self.whatsapp_connection(),
            None => Connection::Offline,
        };
        match &chat {
            Some(Chat::Native(session)) => self.native_opened(session.clone(), window, cx),
            Some(Chat::WhatsApp(session)) => self.whatsapp_opened(session, window, cx),
            _ => {}
        }
        self.rooms.clear();
        self.items.clear();
        self.rooms_state.reset(0);
        self.load_rooms(true, cx);
        self.refresh_own_presence(cx);
        cx.emit(PageEvent::RoomChanged(None));
        cx.notify();
    }

    pub fn set_connection(&mut self, connection: Connection, cx: &mut Context<Self>) {
        self.connection = connection;
        cx.notify();
    }

    pub fn set_loading(&mut self, loading: bool, cx: &mut Context<Self>) {
        self.loading = loading;
        cx.notify();
    }

    pub fn on_change(&mut self, change: &Change, window: &mut Window, cx: &mut Context<Self>) {
        if change.rooms {
            self.load_rooms(false, cx);
        }
        if self.current_rid().is_some_and(|rid| change.rids.contains(&rid)) {
            self.reload_messages(cx);
            self.schedule_read(window, cx);
        }
        if let Some(thread) = self.thread.clone() {
            thread.update(cx, |thread, cx| {
                if change.rids.contains(&thread.rid) {
                    thread.reload(cx);
                }
            });
        }
    }

    /// Marks the open room read a moment after new messages, if I am looking at them.
    pub fn schedule_read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.chat {
            Some(Chat::Native(_)) => return self.schedule_native_read(window, cx),
            Some(Chat::WhatsApp(_)) => return self.schedule_whatsapp_read(window, cx),
            _ => {}
        }
        self.read_generation += 1;
        let generation = self.read_generation;
        let (Some(session), Some(rid)) = (self.session(), self.current_rid()) else { return };
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.read_generation == generation && this.watching_end(window, cx) {
                    ui::fire(async move { session.mark_read(&rid).await });
                }
            });
        })
        .detach();
    }

    /// The end of the open room is under the user's eyes.
    pub fn watching_end(&self, window: &Window, cx: &App) -> bool {
        window.is_window_active()
            && self.shows_room()
            && self.stage == Stage::Room
            && self.thread.is_none()
            && self.list.read(cx).is_pinned()
    }

    /// The room list's "Mark as unread" (`unread`) or "Mark as read". The room
    /// open when marked unread is left first, as the official web client does:
    /// still open, it would read itself again with the next message or focus.
    pub fn mark_room(&mut self, rid: &str, unread: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session() else { return };
        if unread && self.current_rid().as_deref() == Some(rid) {
            self.leave_room(window, cx);
        }
        let (expected, rid) = (session.clone(), rid.to_owned());
        cx.work(
            async move { if unread { session.mark_unread(&rid).await } else { session.mark_room_read(&rid).await } },
            move |this, result, cx| {
                if let Err(e) = result
                    && this.shows_session(&expected)
                {
                    eprintln!("Read state not changed: {e}");
                    let empty = e.error_type.as_deref() == Some(rv_core::actions::NOTHING_TO_UNREAD);
                    this.toast(t(if empty { "rooms.nothing_unread" } else { "rooms.mark_failed" }), cx);
                }
            },
        );
    }

    /// Shows no room: the open one is left, and nothing reads it (a pending
    /// read is dropped) until it is opened again.
    pub fn leave_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read_generation += 1;
        if let Some(session) = self.session() {
            session.close_room();
        }
        window.blur(cx);
        self.current = None;
        self.thread = None;
        self.context = None;
        self.typing = None;
        self.callable = false;
        self.stage = Stage::Empty;
        self.content_shown = false;
        self.hide_notes(cx);
        self.list.update(cx, |list, cx| {
            list.set_detached(false, cx);
            list.clear(cx);
        });
        cx.emit(PageEvent::RoomChanged(None));
        cx.notify();
    }

    /// Back to the window: what arrived meanwhile in the open room is now seen.
    pub fn window_activated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.thread_inbox.update(cx, |inbox, cx| inbox.on_window_active(cx));
        let unread = self
            .current_rid()
            .and_then(|rid| self.rooms.iter().find(|r| r.rid == rid).map(|r| r.unread > 0 || r.alert));
        if unread == Some(true) {
            self.schedule_read(window, cx);
        }
        self.read_open_thread(window, cx);
    }

    /// Unlocked or locked: encrypted rows and previews are built again.
    pub fn on_e2e(&mut self, cx: &mut Context<Self>) {
        self.on_avatar(cx);
    }

    /// A photo changed: rows are read again so they ask for the new one.
    pub fn on_avatar(&mut self, cx: &mut Context<Self>) {
        self.load_rooms(true, cx);
        self.list.update(cx, |list, cx| list.rebind(cx));
        if let Some(thread) = self.thread.clone() {
            let list = thread.read(cx).list.clone();
            list.update(cx, |list, cx| list.rebind(cx));
        }
        cx.notify();
    }

    pub fn on_presence(&mut self, cx: &mut Context<Self>) {
        self.refresh_own_presence(cx);
        self.load_rooms(true, cx);
    }

    pub fn show_own_presence(&mut self, status: &str, cx: &mut Context<Self>) {
        if rv_core::account::STATUSES.contains(&status) {
            self.own_presence = Presence::parse(status);
            cx.notify();
        }
    }

    pub fn refresh_own_presence(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.session() {
            if let Some(presence) = session.presence(&session.info.user_id) {
                self.show_own_presence(presence.as_str(), cx);
            }
            return;
        }
        let Some(session) = self.native_session().filter(|s| s.profiles_available()) else { return };
        let revision = session
            .store
            .profile_identity(&session.info.user_id)
            .ok()
            .flatten()
            .map_or_else(|| "initial".into(), |person| person.revision);
        if self.own_profile_revision == revision {
            return;
        }
        self.own_profile_revision = revision.clone();
        let expected = session.clone();
        cx.work(async move { session.own_profile().await }, move |this, own, cx| {
            if !this.shows_native(&expected) || this.own_profile_revision != revision {
                return;
            }
            match own {
                Ok(own) => {
                    let status = serde_json::to_value(own.profile.status).unwrap_or_default();
                    this.show_own_presence(status.as_str().unwrap_or_default(), cx);
                    this.own_profile_revision = own.profile.revision;
                }
                Err(_) => this.own_profile_revision.clear(),
            }
        });
    }

    pub fn on_typing(&mut self, rid: &str, cx: &mut Context<Self>) {
        if self.current_rid().as_deref() != Some(rid) {
            return;
        }
        let names = match &self.chat {
            Some(Chat::Legacy(session)) => session.typing(rid),
            Some(Chat::Native(session)) => session.typing(rid, None),
            Some(Chat::WhatsApp(session)) => session.typing(rid),
            None => return,
        };
        self.typing = match names.as_slice() {
            [] => None,
            [a] => Some(tf("typing.one", &[("a", a)])),
            [a, b] => Some(tf("typing.two", &[("a", a), ("b", b)])),
            _ => Some(tf("typing.many", &[("n", &names.len().to_string())])),
        };
        cx.notify();
    }

    pub fn on_upload(&mut self, rid: &str, cx: &mut Context<Self>) {
        if self.current_rid().as_deref() == Some(rid) {
            cx.notify();
        }
    }

    pub fn reload_all(&mut self, cx: &mut Context<Self>) {
        self.load_rooms(false, cx);
        self.reload_messages(cx);
    }

    /// The rows of the open room as the store has them now.
    pub fn reload_messages(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.current.clone() else { return };
        cx.notify();
        let session = match self.chat.clone() {
            Some(Chat::Legacy(session)) => session,
            Some(Chat::Native(session)) => return self.reload_native_messages(&session, &open, cx),
            Some(Chat::WhatsApp(session)) => return self.reload_whatsapp_messages(&session, &open.rid, cx),
            None => return,
        };
        let rows = match &self.context {
            // A row the store also holds is the one live events keep up to date.
            Some(history) => {
                let rows = history.rows();
                let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
                let stored: HashMap<String, MessageRow> =
                    session.store.messages_by_id(&ids).into_iter().map(|r| (r.id.clone(), r)).collect();
                rows.into_iter().map(|r| stored.get(&r.id).cloned().unwrap_or(r)).collect()
            }
            None => session.store.messages(&open.rid, self.limit),
        };
        let receipt = session.read_receipt(&open.rid, &rows);
        self.list.update(cx, |list, cx| {
            list.set_receipt(receipt);
            list.set_rows(rows, cx);
        });
    }

    /// The oldest message of the local history, which runs unbroken to the present.
    fn local_oldest(&self, session: &Session, rid: &str) -> Option<i64> {
        session.store.messages(rid, self.limit).first().map(|r| r.ts)
    }

    fn show_context(&mut self, history: History, cx: &mut Context<Self>) {
        let reached = !history.has_newer;
        self.context = Some(history);
        if reached {
            self.merge_context(cx);
        } else {
            self.list.update(cx, |list, cx| list.set_detached(true, cx));
            self.reload_messages(cx);
        }
    }

    /// The stretch reached the local history: it joins it, and the room is live again.
    fn merge_context(&mut self, cx: &mut Context<Self>) {
        let Some(history) = self.context.take() else { return };
        let Some(session) = self.session() else { return };
        session.store.write(|w| {
            for message in history.messages() {
                w.upsert_message(message);
            }
        });
        if let Some(oldest) = history.oldest_ts() {
            self.limit = session.store.count_since(history.rid(), oldest).max(self.limit);
        }
        self.has_older = history.has_older;
        self.list.update(cx, |list, cx| list.set_detached(false, cx));
        self.reload_messages(cx);
    }

    fn leave_context(&mut self, cx: &mut Context<Self>) {
        if self.context.take().is_some() {
            self.list.update(cx, |list, cx| list.set_detached(false, cx));
            self.reload_messages(cx);
        }
    }

    /// One more page of the stretch, older or newer; false when there is none.
    fn context_page(&mut self, newer: bool, cx: &mut Context<Self>) -> Task<bool> {
        let Some(mut history) = self.context.clone() else { return Task::ready(false) };
        if self.loading || !(if newer { history.has_newer } else { history.has_older }) {
            return Task::ready(false);
        }
        let Some(session) = self.session() else { return Task::ready(false) };
        let local_oldest = self.local_oldest(&session, history.rid());
        self.set_loading(true, cx);
        cx.spawn(async move |this, cx| {
            let read = on_tokio(async move {
                let read = if newer {
                    history.newer(&session.sync, local_oldest, chrono::Utc::now().timestamp_millis()).await
                } else {
                    history.older(&session.sync).await
                };
                read.map(|()| history)
            })
            .await;
            this.update(cx, |this, cx| {
                this.set_loading(false, cx);
                let Ok(history) = read else { return false };
                if this.context.as_ref().is_none_or(|now| now.rid() != history.rid()) {
                    return false;
                }
                this.show_context(history, cx);
                true
            })
            .unwrap_or(false)
        })
    }

    pub fn open_room(&mut self, rid: &str, window: &mut Window, cx: &mut Context<Self>) {
        match &self.chat {
            Some(Chat::Native(_)) => return self.open_native_room(rid, window, cx),
            Some(Chat::WhatsApp(_)) => return self.open_whatsapp_room(rid, window, cx),
            _ => {}
        }
        let Some(session) = self.session() else { return };
        let Some(room) = self.rooms.iter().find(|r| r.rid == rid).cloned() else { return };
        if !self.enter_room(&room, window, cx) {
            return;
        }
        let unread = room.unread > 0 || room.alert;
        let seen = session.store.last_seen(rid).filter(|_| unread);
        let after = seen.map(|seen| (seen, session.info.user_id.clone()));
        self.list.update(cx, |list, cx| list.set_unread_after(after, cx));
        self.ask_what_is_allowed(&session, &room, cx);
        self.reload_messages(cx);
        self.composer.update(cx, |composer, cx| composer.focus(window, cx));

        self.set_loading(true, cx);
        let (expected, unread) = (session.clone(), self.open_unread);
        let (rid, kind) = (room.rid.clone(), room.kind.clone());
        cx.work(
            async move {
                if unread { session.open_room_unread(&rid, &kind).await } else { session.open_room(&rid, &kind).await }
            },
            move |this, page, cx| {
                if !this.shows_session(&expected) || this.current_rid().as_deref() != Some(&room.rid) {
                    return;
                }
                if let Ok(page) = page {
                    this.has_older = page.more.unwrap_or(page.count as i64 >= HISTORY_PAGE);
                }
                this.set_loading(false, cx);
                this.list.update(cx, |list, cx| {
                    if !list.holds_reveal() {
                        list.scroll_to_bottom(cx);
                    }
                });
            },
        );
    }

    /// What every provider does as a room opens: the page shows it, empty, its
    /// composer ready. False when it was open already.
    pub fn enter_room(&mut self, room: &RoomRow, window: &mut Window, cx: &mut Context<Self>) -> bool {
        cx.emit(PageEvent::RoomOpened(room.rid.clone()));
        self.content_shown = true;
        if self.current_rid().as_deref() == Some(&room.rid) && self.stage == Stage::Room {
            cx.notify();
            return false;
        }
        self.remember(&room.rid, cx);
        let chat = self.chat.clone();
        self.current = Some(OpenRoom::of(room, self.native_session().is_some()));
        self.stage = Stage::Room;
        self.typing = None;
        self.callable = false;
        self.limit = HISTORY_PAGE;
        self.has_older = true;
        self.thread = None;
        self.context = None;
        self.composer.update(cx, |composer, cx| {
            composer.clear_reply(cx);
            if let Some(chat) = &chat {
                composer.bind(chat, &room.rid, None, window, cx);
            }
        });
        self.list.update(cx, |list, cx| {
            list.set_detached(false, cx);
            list.forget_reveal();
            list.clear(cx);
            list.set_unread_after(None, cx);
        });
        self.reveal_open_room();
        cx.emit(PageEvent::RoomChanged(Some(room.name.clone())));
        cx.notify();
        true
    }

    /// Read-only, or made so while open: those my roles let write
    /// (`post-readonly`) keep the composers. The permissions are read once per session.
    fn ask_what_is_allowed(&mut self, session: &Arc<Session>, room: &RoomRow, cx: &mut Context<Self>) {
        let (s, rid) = (session.clone(), room.rid.clone());
        let (expected, open) = (session.clone(), room.rid.clone());
        cx.work(async move { s.may_post_read_only(&rid).await }, move |this, allowed, cx| {
            if allowed
                && this.shows_session(&expected)
                && let Some(current) = this.current.as_mut().filter(|current| current.rid == open)
            {
                current.post_read_only = true;
                let locked = current.locked();
                if let Some(thread) = this.thread.clone() {
                    thread.update(cx, |thread, cx| thread.set_read_only(locked, cx));
                }
                cx.notify();
            }
        });
        if room.read_only {
            return;
        }
        let (s, rid) = (session.clone(), room.rid.clone());
        let (expected, open) = (session.clone(), room.rid.clone());
        cx.work(async move { s.room_callable(&rid).await }, move |this, available, cx| {
            if this.shows_session(&expected) && this.current_rid().as_deref() == Some(&open) {
                this.callable = available;
                cx.notify();
            }
        });
    }

    /// `open_room`, the room left unread until something else reads it.
    pub fn open_room_unread(&mut self, rid: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_unread = true;
        self.open_room(rid, window, cx);
        self.open_unread = false;
    }

    /// The room, scrolled to that message: what a notification opens.
    pub fn open_message(&mut self, rid: &str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_room(rid, window, cx);
        if self.current_rid().as_deref() != Some(rid) {
            return;
        }
        if let Some(native) = self.native_session()
            && let Ok(Some(rank)) = native.store.message_rank(rid, id)
        {
            self.limit = self.limit.max(i64::from(rank) + HISTORY_PAGE);
            self.reload_messages(cx);
        }
        self.list.update(cx, |list, cx| list.reveal(id, cx));
        self.composer.update(cx, |composer, cx| composer.focus(window, cx));
    }

    /// One more page of history; false when there is none, or one is already coming.
    pub fn older_page(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        if self.context.is_some() {
            return self.context_page(false, cx);
        }
        let session = match &self.chat {
            Some(Chat::Native(_)) => return self.native_history(true, cx),
            // WhatsApp's helper keeps what it has; there is no server history to page back.
            Some(Chat::WhatsApp(_)) | None => return Task::ready(false),
            Some(Chat::Legacy(session)) => session.clone(),
        };
        if self.loading || !self.has_older {
            return Task::ready(false);
        }
        let (Some(open), Some(oldest)) = (self.current.clone(), self.list.read(cx).oldest().map(|r| r.ts)) else {
            return Task::ready(false);
        };
        self.set_loading(true, cx);
        cx.spawn(async move |this, cx| {
            let (s, rid, kind) = (session.clone(), open.rid.clone(), open.kind.clone());
            let page = on_tokio(async move { s.sync.load_history(&rid, &kind, Some(oldest)).await }).await;
            this.update(cx, |this, cx| {
                if !this.shows_session(&session) {
                    return false;
                }
                let mut loaded = false;
                if this.current_rid().as_deref() == Some(&open.rid)
                    && let Ok(page) = page
                {
                    // `inclusive` returns the boundary message again: one row means nothing older.
                    if !page.more.unwrap_or(page.count > 1) {
                        this.has_older = false;
                    }
                    // Down to the page and no further: an older message stored on its own
                    // (starred, edited) would hide the hole above it.
                    if let Some(oldest) = page.oldest_ts {
                        this.limit = session.store.count_since(&open.rid, oldest);
                    }
                    this.reload_messages(cx);
                    loaded = true;
                }
                this.set_loading(false, cx);
                loaded
            })
            .unwrap_or(false)
        })
    }

    /// Scrolls the open room to a message; one not loaded, however old, is
    /// shown in the history around it until that reaches the local one.
    pub fn jump_to(&mut self, id: &str, cx: &mut Context<Self>) {
        self.user_navigation(cx);
        self.drop_thread(cx);
        let loaded = self.list.read(cx).row(id).is_some();
        let pages = self.native_session().is_some() || self.session().is_some_and(|s| s.info.teams.is_some());
        if loaded || pages {
            self.list.update(cx, |list, cx| list.reveal(id, cx));
        }
        if loaded {
            return;
        }
        let id = id.to_owned();
        if pages {
            let origin = self.current_rid();
            cx.spawn(async move |this, cx| {
                for _ in 0..30 {
                    let page = this.update(cx, |this, cx| {
                        if this.current_rid() != origin || this.list.read(cx).row(&id).is_some() {
                            return None;
                        }
                        Some(this.older_page(cx))
                    });
                    let Ok(Some(page)) = page else { break };
                    if !page.await {
                        break;
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    if this.current_rid() == origin && this.list.read(cx).row(&id).is_none() {
                        this.list.update(cx, |list, _| list.forget_reveal());
                        this.toast(t("marked.not_loaded"), cx);
                    }
                });
            })
            .detach();
            return;
        }
        let (Some(open), Some(session)) = (self.current.clone(), self.session()) else { return };
        let local_oldest = self.local_oldest(&session, &open.rid);
        self.set_loading(true, cx);
        let (rid, kind, target) = (open.rid.clone(), open.kind.clone(), id.clone());
        cx.work(
            async move {
                let now = chrono::Utc::now().timestamp_millis();
                History::around(&session.sync, &rid, &kind, &target, local_oldest, now).await
            },
            move |this, history, cx| {
                this.set_loading(false, cx);
                if this.current_rid().as_deref() != Some(&open.rid) {
                    return;
                }
                match history {
                    Ok(Some(history)) => {
                        this.show_context(history, cx);
                        this.list.update(cx, |list, cx| list.reveal(&id, cx));
                    }
                    _ => this.toast(t("marked.not_loaded"), cx),
                }
            },
        );
    }

    /// A message found across rooms: its room, scrolled to it, or its thread.
    pub fn open_search_hit(
        &mut self,
        rid: &str,
        id: &str,
        thread: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.user_navigation(cx);
        self.open_room(rid, window, cx);
        if self.current_rid().as_deref() != Some(rid) {
            self.toast(t("marked.not_loaded"), cx);
            return;
        }
        match thread {
            Some(root) => self.open_thread(root, window, cx),
            None => self.jump_to(id, cx),
        }
    }

    pub fn composer_event(
        &mut self,
        event: &ComposerEvent,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ComposerEvent::Submit(text) if in_thread => self.send_in_thread(text, window, cx),
            ComposerEvent::Submit(text) => self.send_text(text, window, cx),
            ComposerEvent::EditLast => self.edit_last(in_thread, window, cx),
            ComposerEvent::Error(text) => self.toast(text.clone(), cx),
            ComposerEvent::SendFiles(outgoing) => self.send_files(outgoing.clone(), in_thread, window, cx),
        }
    }

    pub fn send_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.current.clone() else { return };
        match &self.chat {
            Some(Chat::Native(_)) => self.send_native(&open, text, window, cx),
            Some(Chat::WhatsApp(_)) => self.send_whatsapp(text, window, cx),
            Some(Chat::Legacy(_)) => {
                let composer = self.composer.clone();
                self.send_or_run(&composer, &open.rid, None, text, false, window, cx);
            }
            None => {}
        }
    }

    /// Sends `text`, or runs it when it names a slash command; a command the
    /// server refuses goes back into `composer`. A thread reply also goes to
    /// the room when `shown`.
    #[allow(clippy::too_many_arguments)]
    pub fn send_or_run(
        &mut self,
        composer: &Entity<Composer>,
        rid: &str,
        thread: Option<&str>,
        text: &str,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session() else { return };
        if (thread.is_none() || shown) && self.list.read(cx).is_detached() {
            self.list.update(cx, |list, cx| list.jump(cx));
        }
        let (rid, thread, text) = (rid.to_owned(), thread.map(str::to_owned), text.to_owned());
        if rv_core::commands::split(&text).is_none() {
            ui::fire(async move { session.send_reply(&rid, &text, thread.as_deref(), shown).await });
            return;
        }
        let place = composer.read(cx).place(cx);
        let (composer, draft) = (composer.downgrade(), text.clone());
        cx.work_in(
            window,
            async move {
                match session.run_command(&rid, &text, thread.as_deref()).await {
                    Some(result) => result.err(),
                    None => {
                        session.send_reply(&rid, &text, thread.as_deref(), shown).await;
                        None
                    }
                }
            },
            move |this, failed, window, cx| {
                let Some(error) = failed else { return };
                this.toast(tf("command.failed", &[("error", &error.message)]), cx);
                let _ = composer.update(cx, |composer, cx| {
                    if composer.place(cx) == place && composer.text(cx).is_empty() {
                        composer.set_text(&draft, window, cx);
                    }
                });
            },
        );
    }

    /// The user went somewhere by themselves.
    pub fn user_navigation(&mut self, cx: &mut Context<Self>) {
        self.native.forget_pending();
        self.navigation_generation += 1;
        cx.emit(PageEvent::UserNavigation);
    }

    /// Opens a room the user picked, and joins it when it is a voice channel.
    pub fn pick_room(&mut self, rid: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.user_navigation(cx);
        self.open_room(rid, window, cx);
        self.voice_channel_opened(rid, window, cx);
    }

    /// Opens the room before or after the open one in the list (Shift+Up /
    /// Shift+Down), folded sections skipped; false when there is none.
    pub fn step_room(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let order: Vec<Option<String>> = self.items.iter().map(|item| item.rid().map(str::to_owned)).collect();
        let next = rv_core::rooms::step(&order, self.current_rid().as_deref(), forward);
        if let Some(rid) = &next {
            self.open_room(rid, window, cx);
        }
        next.is_some()
    }

    /// Mouse back: out of a thread, then from the room to the list when one
    /// pane shows, then to the state before: the notes closed, the room opened before.
    pub fn navigate_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let notes = self.notes_shown();
        if self.thread.is_some() && self.shows_room() {
            self.close_thread(window, cx);
        } else if notes && self.history_at == 0 {
            self.hide_notes(cx);
        } else if self.narrow && !notes && self.content_shown {
            self.content_shown = false;
            cx.notify();
        } else if self.history_at > 0 {
            self.walk_to(self.history_at - 1, window, cx);
        }
    }

    /// Mouse forward: back into the open room from the list, then to the state
    /// left by going back: the notes reopened, the room left.
    pub fn navigate_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.narrow && !self.content_shown && self.current.is_some() {
            self.content_shown = true;
            cx.notify();
        } else if self.history_at + 1 < self.history.len() {
            self.walk_to(self.history_at + 1, window, cx);
        }
    }

    fn walk_to(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((account, rid, notes)) = self.history.get(at).cloned() else { return };
        self.user_navigation(cx);
        if self.account_key().as_deref() != Some(account.as_str()) {
            cx.emit(PageEvent::WalkAccount { account, at, rid });
            return;
        }
        self.history_at = at;
        if self.current_rid().as_deref() != Some(rid.as_str()) {
            self.walking = true;
            self.open_room(&rid, window, cx);
            self.walking = false;
        }
        self.show_notes_state(notes, window, cx);
    }

    /// Back or forward arrived on another account; its room opens next, and
    /// its notes with it when that state had them.
    pub fn walked(&mut self, at: usize) {
        self.history_at = at;
        self.notes_after_walk = self.history.get(at).filter(|entry| entry.2).map(|entry| entry.1.clone());
    }

    /// An account signed out or gone: back and forward no longer reach it.
    pub fn forget_history(&mut self, account: &str) {
        let at = self.history_at;
        let before = self.history.iter().take(at).filter(|(a, ..)| a != account).count();
        let kept = self.history.get(at).is_some_and(|(a, ..)| a != account);
        self.history.retain(|(a, ..)| a != account);
        self.history_at = if kept { before } else { before.saturating_sub(1) };
    }

    fn remember(&mut self, rid: &str, cx: &mut Context<Self>) {
        self.leave_notes_of_another_room(rid, cx);
        if self.notes_after_walk.as_deref() == Some(rid) {
            self.notes_after_walk = None;
            self.in_window(|this, window, cx| this.show_notes_state(true, window, cx), cx);
        }
        if self.walking {
            return;
        }
        let Some(account) = self.account_key() else { return };
        if self.history.get(self.history_at).is_some_and(|(a, r, _)| *a == account && r == rid) {
            return;
        }
        self.push_history(account, rid.to_owned(), false);
    }

    pub(crate) fn push_history(&mut self, account: String, rid: String, notes: bool) {
        let keep = if self.history.is_empty() { 0 } else { self.history_at + 1 };
        self.history.truncate(keep);
        self.history.push((account, rid, notes));
        self.history_at = self.history.len() - 1;
    }

    /// What is selected in the messages, the room's or its thread's.
    pub fn selection_text(&self, cx: &App) -> Option<String> {
        let thread = self.thread.as_ref().and_then(|thread| thread.read(cx).list.read(cx).selection_text());
        thread.or_else(|| self.list.read(cx).selection_text())
    }

    /// Copies what is selected in the messages; false when nothing is.
    pub fn copy_selection(&self, cx: &mut App) -> bool {
        let text = self.selection_text(cx);
        if let Some(text) = &text {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        }
        text.is_some()
    }

    /// The text a message's edit starts from, mentions spelled as the server needs.
    pub fn edit_text(&self, row: &MessageRow) -> String {
        let text = row.text.as_deref().unwrap_or_default();
        self.session().map_or_else(|| text.to_owned(), |session| session.edit_text(text))
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        cx.emit(PageEvent::Logout);
    }
}
