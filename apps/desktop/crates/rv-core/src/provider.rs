//! One signed-in account, whichever kind of server it speaks to: the
//! operations both sessions offer, behind one type the UIs hold instead of
//! choosing between `Session` and `NativeSession` at every call. `Legacy` is
//! Rocket.Chat, Mattermost or kChat (`Session`, which picks among them through
//! its own `Backend`); `Native` is the Vibez server (`NativeSession`);
//! `WhatsApp` is a linked WhatsApp device driven by a local helper
//! (`WaSession`), with no server of ours and far fewer features.
//!
//! Errors come back as `RestError`, the native ones through
//! `native::rest_error`, which is what the UIs already display. What only one
//! kind of server has (MLS on the Vibez server, Rocket.Chat's E2EE,
//! bots, workflows, voice) stays on its session: reach it with `legacy()` or
//! `native()`.

use std::sync::Arc;

use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::native::store::StoreChange;
use crate::native::{self, NativeSession};
use crate::rest::RestError;
use crate::rooms::Found;
use crate::session::{Session, SessionEvent, SessionInfo};
use crate::store::{Change, MessageRow};
use crate::whatsapp_session::{Notice, WaSession};

/// What a UI hears from an account, whichever server it speaks to.
#[derive(Debug)]
pub enum ChatEvent {
    /// These rooms or messages changed: Rocket.Chat, Mattermost and kChat say which.
    Changed(Change),
    /// Something changed without saying what (the Vibez server outside
    /// its live traffic), or changes were missed: read everything again. Arrives in
    /// bursts; a UI may fold a burst into one reload.
    Reload,
    /// Vibez live traffic that touched only these rooms' rows and
    /// messages: a UI showing none of them refreshes its room list alone.
    /// Arrives in bursts like `Reload`, and folds with it.
    Rooms(Vec<String>),
    /// A message to notify, already checked against the account's state.
    Incoming(crate::notify::Incoming),
    /// The rest of a Rocket.Chat, Mattermost or kChat session's events
    /// (connection, typing, presence, uploads, photos, E2EE, expiry...).
    Session(SessionEvent),
}

#[derive(Clone)]
pub enum Chat {
    Legacy(Arc<Session>),
    Native(Arc<NativeSession>),
    WhatsApp(Arc<WaSession>),
}

impl From<Arc<WaSession>> for Chat {
    fn from(session: Arc<WaSession>) -> Self {
        Chat::WhatsApp(session)
    }
}

impl From<Arc<Session>> for Chat {
    fn from(session: Arc<Session>) -> Self {
        Chat::Legacy(session)
    }
}

impl From<Arc<NativeSession>> for Chat {
    fn from(session: Arc<NativeSession>) -> Self {
        Chat::Native(session)
    }
}

impl Chat {
    /// "Keep my status online": a Teams account only, a no-op elsewhere.
    pub fn set_keep_online(&self, on: bool) {
        if let Chat::Legacy(session) = self {
            session.set_keep_online(on);
        }
    }

    pub fn info(&self) -> &SessionInfo {
        match self {
            Chat::Legacy(session) => &session.info,
            Chat::Native(session) => &session.info,
            Chat::WhatsApp(session) => &session.info,
        }
    }

    pub fn legacy(&self) -> Option<&Arc<Session>> {
        match self {
            Chat::Legacy(session) => Some(session),
            _ => None,
        }
    }

    pub fn native(&self) -> Option<&Arc<NativeSession>> {
        match self {
            Chat::Native(session) => Some(session),
            _ => None,
        }
    }

    pub fn whatsapp(&self) -> Option<&Arc<WaSession>> {
        match self {
            Chat::WhatsApp(session) => Some(session),
            _ => None,
        }
    }

    /// The very same session: a late answer checks it still speaks for the
    /// account on screen before acting.
    pub fn same(&self, other: &Chat) -> bool {
        match (self, other) {
            (Chat::Legacy(a), Chat::Legacy(b)) => Arc::ptr_eq(a, b),
            (Chat::Native(a), Chat::Native(b)) => Arc::ptr_eq(a, b),
            (Chat::WhatsApp(a), Chat::WhatsApp(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// The Activity view's share of this account; None for WhatsApp, whose
    /// messages carry no mentions or threads and whose reactors are phone ids.
    pub fn activity(&self) -> Option<crate::activity::Activity> {
        match self {
            Chat::Legacy(session) => Some(session.activity()),
            Chat::Native(session) => Some(session.activity()),
            Chat::WhatsApp(_) => None,
        }
    }

    /// Whether the account lists its threads across its rooms.
    pub fn thread_inbox_available(&self) -> bool {
        match self {
            Chat::Legacy(session) => session.thread_inbox_available(),
            Chat::Native(session) => session.thread_inbox_available(),
            Chat::WhatsApp(_) => false,
        }
    }

    /// Whether nothing tells when the list changes, so that it is read again
    /// on a timer and on returning to the app.
    pub fn thread_inbox_polled(&self) -> bool {
        match self {
            Chat::Legacy(session) => session.thread_inbox_polled(),
            Chat::Native(_) | Chat::WhatsApp(_) => false,
        }
    }

    pub async fn thread_inbox(
        &self,
        filter: crate::thread_inbox::Filter,
        cursor: Option<&str>,
    ) -> Result<crate::thread_inbox::Page, RestError> {
        match self {
            Chat::Legacy(session) => session.thread_inbox(filter, cursor).await,
            Chat::Native(session) => session.thread_inbox(filter, cursor).await.map_err(native::rest_error),
            Chat::WhatsApp(_) => Err(RestError::incomplete("thread inbox: not on this server")),
        }
    }

    pub async fn thread_totals(&self) -> Result<crate::thread_inbox::Totals, RestError> {
        match self {
            Chat::Legacy(session) => session.thread_totals().await,
            Chat::Native(session) => session.thread_totals().await.map_err(native::rest_error),
            Chat::WhatsApp(_) => Ok(Default::default()),
        }
    }

    pub async fn mark_all_threads_read(&self) -> Result<(), RestError> {
        match self {
            Chat::Legacy(session) => session.mark_all_threads_read().await,
            Chat::Native(session) => session.mark_all_threads_read().await.map_err(native::rest_error),
            Chat::WhatsApp(_) => Ok(()),
        }
    }

    /// People and channels matching `query`, for "New conversation".
    pub async fn spotlight(&self, query: &str) -> Result<Vec<Found>, RestError> {
        match self {
            Chat::Legacy(session) => session.spotlight(query).await,
            Chat::Native(session) => session.spotlight(query).await.map_err(native::rest_error),
            // The phone's contacts and groups; a person's id and username are their JID.
            Chat::WhatsApp(session) => Ok(session
                .search(query)
                .await
                .map_err(|e| RestError::incomplete(&e))?
                .into_iter()
                .map(|p| {
                    if p.jid.ends_with("@g.us") {
                        Found::Room { id: p.jid, name: p.name, kind: "p".into() }
                    } else {
                        Found::User { id: p.jid.clone(), username: p.jid, name: Some(p.name) }
                    }
                })
                .collect()),
        }
    }

    /// A room's pinned messages, or the ones I starred there, as the
    /// timeline shows them.
    pub async fn marked(&self, rid: &str, starred: bool) -> Result<Vec<MessageRow>, RestError> {
        match self {
            Chat::Legacy(session) => session.marked(rid, starred).await,
            Chat::Native(session) => {
                let ids: Vec<String> =
                    session.marked(rid, starred).await.map_err(native::rest_error)?.into_iter().map(|m| m.id).collect();
                let rows = session
                    .store
                    .selected_messages(&ids)
                    .map_err(|e| RestError::incomplete(&format!("marked messages: {e}")))?;
                Ok(rows.into_iter().map(|r| r.presentation(rid, &session.info.user_id)).collect())
            }
            Chat::WhatsApp(_) => Ok(Vec::new()),
        }
    }

    /// A person, by username or by id when `by_id`, as the profile dialog shows them.
    pub async fn profile(&self, key: &str, by_id: bool) -> Result<crate::info::Profile, RestError> {
        match self {
            Chat::Legacy(session) => session.profile(key, by_id).await,
            Chat::Native(session) => {
                session.profile(key, by_id).await.map(|p| session.profile_presentation(&p)).map_err(native::rest_error)
            }
            Chat::WhatsApp(session) => session.profile(key).await.map_err(|e| RestError::incomplete(&e)),
        }
    }

    /// Messages of a room matching `text`, on the server.
    pub async fn search(&self, rid: &str, text: &str) -> Result<Vec<crate::normalize::Message>, RestError> {
        match self {
            Chat::Legacy(session) => session.search(rid, text).await,
            Chat::Native(session) => session.search(rid, text).await.map_err(native::rest_error),
            Chat::WhatsApp(_) => Ok(Vec::new()),
        }
    }

    /// A room's "Media and files", a page from `cursor` (None: the first).
    /// A Vibez private room answers `private_room`: the UI reads its open
    /// private view instead (`room_files::of_rows`).
    pub async fn room_files(
        &self,
        rid: &str,
        cursor: Option<&str>,
    ) -> Result<crate::room_files::RoomFilePage, RestError> {
        match self {
            Chat::Legacy(session) => session.room_files(rid, cursor).await,
            Chat::Native(session) => session.room_files(rid, cursor).await.map_err(native::rest_error),
            Chat::WhatsApp(session) => Ok(if cursor.is_none() { session.room_files(rid) } else { Default::default() }),
        }
    }

    /// The account's events, in order, until its session ends or the
    /// receiver is dropped; the task forwarding them is returned to be
    /// aborted when the account is closed. Must run inside a tokio runtime.
    pub fn events(&self) -> (mpsc::Receiver<ChatEvent>, JoinHandle<()>) {
        let (tx, rx) = mpsc::channel(64);
        let task = match self {
            Chat::Legacy(session) => {
                let (mut changes, mut events) = (session.store.changes(), session.events());
                tokio::spawn(async move {
                    loop {
                        let event = tokio::select! {
                            c = changes.recv() => match c {
                                Ok(change) => ChatEvent::Changed(change),
                                Err(RecvError::Lagged(_)) => ChatEvent::Reload,
                                Err(RecvError::Closed) => return,
                            },
                            e = events.recv() => match e {
                                Ok(SessionEvent::Incoming(incoming)) => ChatEvent::Incoming(*incoming),
                                Ok(event) => ChatEvent::Session(event),
                                Err(RecvError::Lagged(_)) => continue,
                                Err(RecvError::Closed) => return,
                            },
                        };
                        if tx.send(event).await.is_err() {
                            return;
                        }
                    }
                })
            }
            Chat::Native(session) => {
                let (mut incoming, mut changes, mut events) =
                    (session.incoming(), session.store.changes(), session.events());
                // Weak: the forwarder must not keep a closed account alive.
                let session = Arc::downgrade(session);
                tokio::spawn(async move {
                    loop {
                        let event = tokio::select! {
                            n = incoming.recv() => match n {
                                Ok(incoming) => {
                                    let Some(session) = session.upgrade() else { return };
                                    if !session.notification_current(&incoming) {
                                        continue;
                                    }
                                    ChatEvent::Incoming(incoming)
                                }
                                Err(RecvError::Lagged(_)) => continue,
                                Err(RecvError::Closed) => return,
                            },
                            c = changes.recv() => match c {
                                Ok(StoreChange::Rooms(rooms)) => ChatEvent::Rooms(rooms),
                                Ok(StoreChange::All) | Err(RecvError::Lagged(_)) => ChatEvent::Reload,
                                Err(RecvError::Closed) => return,
                            },
                            e = events.recv() => match e {
                                Err(RecvError::Closed) => return,
                                _ => ChatEvent::Reload,
                            },
                        };
                        if tx.send(event).await.is_err() {
                            return;
                        }
                    }
                })
            }
            Chat::WhatsApp(session) => {
                let (mut changes, mut notices) = (session.subscribe(), session.notices());
                let session = Arc::downgrade(session);
                tokio::spawn(async move {
                    let mut connection = None;
                    loop {
                        let event = tokio::select! {
                            c = changes.changed() => match c {
                                Ok(()) => {
                                    let Some(session) = session.upgrade() else { return };
                                    let now = session.connection();
                                    if connection.as_ref() != Some(&now) {
                                        connection = Some(now);
                                        if tx.send(ChatEvent::Session(SessionEvent::Connection(now))).await.is_err() {
                                            return;
                                        }
                                    }
                                    ChatEvent::Reload
                                }
                                Err(_) => return,
                            },
                            n = notices.recv() => match n {
                                Ok(Notice::Incoming(incoming)) => ChatEvent::Incoming(*incoming),
                                Ok(Notice::Expired) => ChatEvent::Session(SessionEvent::Expired),
                                // Calls ring through the window, which watches every account.
                                Ok(Notice::Ring(..) | Notice::RingEnded(_)) => continue,
                                Err(RecvError::Lagged(_)) => continue,
                                Err(RecvError::Closed) => return,
                            },
                        };
                        if tx.send(event).await.is_err() {
                            return;
                        }
                    }
                })
            }
        };
        (rx, task)
    }
}
