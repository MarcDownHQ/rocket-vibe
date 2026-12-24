//! Where an account's messages come from, one kind of server at a time.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rv_client::NativeClient;

use super::{Fault, Gap, ReadRoom};
use crate::native::store::NativeStore;
use crate::native::{self, Identity};
use crate::session::SessionInfo;
use crate::store::{MessageRow, Store};
use crate::sync::{RangePage, SyncEngine};
use crate::teams::auth::Tokens;
use crate::whatsapp::{self, SavedError, Snapshot};
use crate::whatsapp_session::{KeySource, chat_rows};

/// At most this many pages of one Vibez thread in one answer.
const THREAD_PAGES: usize = 100;
/// A WhatsApp state saved this recently counts as up to date.
const SAVED_FRESH_MS: i64 = 60_000;
const COPY_FRESH: Duration = Duration::from_secs(2);

const NO_STORE: Fault = Fault::Unavailable("this computer's copy of the account could not be read");
const NO_STATE: Fault = Fault::Unavailable("this computer holds no WhatsApp history; open RocketVibe to link it again");
const NO_KEY: Fault = Fault::Unavailable("the key of the WhatsApp history could not be read from the keyring");
const MOVED: Fault = Fault::Unavailable("the server's identity changed; open RocketVibe to check it");

/// The bounds of a walk, both included.
#[derive(Debug, Clone, Copy)]
pub(super) struct Span {
    pub since: Option<i64>,
    pub until: i64,
}

impl Span {
    fn holds(&self, ts: i64) -> bool {
        ts <= self.until && self.since.is_none_or(|since| ts >= since)
    }
}

/// What one request, or one thread, brought.
#[derive(Debug, Default)]
pub(super) struct Chunk {
    pub rows: Vec<MessageRow>,
    /// Room and thread, each read apart.
    pub threads: Vec<(String, String)>,
    pub next: Option<String>,
    pub reached: Option<i64>,
    pub withheld: bool,
}

impl Chunk {
    fn of(rid: &str, page: RangePage) -> Self {
        Self {
            rows: page.messages.iter().map(MessageRow::from).collect(),
            threads: page.threads.into_iter().map(|thread| (rid.to_owned(), thread)).collect(),
            next: page.next,
            reached: page.reached,
            withheld: page.withheld,
        }
    }
}

pub(super) enum Source {
    Engine { store: Arc<Store>, sync: Arc<SyncEngine>, disk: Disk<Store> },
    Vibez(Box<Vibez>),
    WhatsApp { path: PathBuf, entry: String, keys: KeySource, saved: Box<Snapshot>, saved_at: i64 },
}

/// The store as the app last wrote it, copied again once the copy has aged.
pub(super) struct Disk<T> {
    path: PathBuf,
    copy: std::sync::Mutex<Option<(Instant, Arc<T>)>>,
}

impl<T> Disk<T> {
    fn at(path: PathBuf) -> Self {
        Self { path, copy: Default::default() }
    }

    fn read(&self, copy: impl FnOnce(&Path) -> rusqlite::Result<T>) -> Result<Arc<T>, Fault> {
        let mut held = self.copy.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((at, store)) = held.as_ref()
            && at.elapsed() < COPY_FRESH
        {
            return Ok(store.clone());
        }
        let store = Arc::new(copy(&self.path).map_err(|_| NO_STORE)?);
        *held = Some((Instant::now(), store.clone()));
        Ok(store)
    }
}

pub(super) struct Vibez {
    disk: Disk<NativeStore>,
    identity: Identity,
    uid: String,
    client: NativeClient,
    store: NativeStore,
}

impl Source {
    pub fn open(info: &SessionInfo, path: &Path, keys: KeySource, teams: Option<Arc<Tokens>>) -> Result<Self, Fault> {
        let path = path.to_owned();
        if let Some(state) = whatsapp::state_id(&info.base_url) {
            let (_, entry) = whatsapp::state_location(Path::new(""), state);
            return Ok(Self::WhatsApp { path, entry, keys, saved: Box::default(), saved_at: 0 });
        }
        if let Some(identity) = info.native.clone() {
            let mut client = NativeClient::new(&info.base_url).map_err(|_| Fault::Offline)?;
            client.restore(info.auth_token.clone());
            let store = NativeStore::copy_of(&path, identity.clone()).map_err(|_| NO_STORE)?;
            let uid = info.user_id.clone();
            return Ok(Self::Vibez(Box::new(Vibez { disk: Disk::at(path), identity, uid, client, store })));
        }
        let base = info.base_url.parse().map_err(|_| Fault::Offline)?;
        let store = Arc::new(Store::snapshot(&path).map_err(|_| NO_STORE)?);
        let (_, sync) = crate::session::engine(info, base, store.clone(), teams);
        Ok(Self::Engine { store, sync, disk: Disk::at(path) })
    }

    /// Who wrote my messages, as rows name them.
    pub fn me<'a>(&'a self, info: &'a SessionInfo) -> &'a str {
        if matches!(self, Self::WhatsApp { .. }) { "me" } else { &info.user_id }
    }

    pub async fn refresh(&mut self) -> Result<(), Fault> {
        match self {
            Self::Engine { sync, .. } => sync.catch_up_global().await.map_err(|e| Fault::from(&e)),
            Self::Vibez(vibez) => vibez.refresh().await,
            Self::WhatsApp { path, entry, keys, saved, saved_at } => {
                if !path.exists() {
                    return Err(NO_STATE);
                }
                let key = zeroize::Zeroizing::new(keys(entry.clone(), true).await.map_err(|_| NO_KEY)?);
                let state = path.clone();
                let read = move || {
                    let at = std::fs::metadata(&state).and_then(|m| m.modified()).map(chrono::DateTime::from);
                    let at = at.map_or(0, |at: chrono::DateTime<chrono::Utc>| at.timestamp_millis());
                    whatsapp::saved(&state, &key).map(|saved| (Box::new(saved), at))
                };
                (*saved, *saved_at) =
                    tokio::task::spawn_blocking(read).await.map_err(|_| NO_STORE)?.map_err(|e| match e {
                        SavedError::Missing => NO_STATE,
                        SavedError::Unreadable => NO_STORE,
                    })?;
                Ok(())
            }
        }
    }

    pub fn rooms(&self, settled: bool) -> Result<Vec<ReadRoom>, Fault> {
        match self {
            Self::Engine { store, sync, .. } => {
                let quiet = if settled { sync.quiet_since() } else { Default::default() };
                let room = |hidden| {
                    let quiet = &quiet;
                    move |row: crate::store::RoomRow| ReadRoom { quiet: quiet.get(&row.rid).copied(), row, hidden }
                };
                let listed = store.rooms().into_iter().map(room(false));
                Ok(listed.chain(store.hidden_rooms().into_iter().map(room(true))).collect())
            }
            Self::Vibez(vibez) => vibez.rooms().map_err(|_| NO_STORE),
            Self::WhatsApp { saved, .. } => {
                let room = |row: crate::store::RoomRow| ReadRoom { quiet: Some(row.last_ts), row, hidden: false };
                Ok(chat_rows(saved).into_iter().map(room).collect())
            }
        }
    }

    /// What the source cannot tell of a range, whatever it answers.
    pub fn limits(&self, span: Span, room: Option<&str>) -> Vec<Gap> {
        let Self::WhatsApp { saved, saved_at, .. } = self else { return Vec::new() };
        let mut gaps = Vec::new();
        let gap = |since, until, reason: &str| Gap { room: None, since, until, reason: reason.to_owned() };
        let of_room = |m: &&whatsapp::WireMessage| room.is_none_or(|rid| m.chat == rid);
        let oldest = saved.messages.values().filter(of_room).map(|m| m.ts).min().unwrap_or(span.until);
        let reason = if room.is_some() {
            "WhatsApp gives older messages to the linked app only; this computer holds none before this one"
        } else {
            "WhatsApp gives older messages to the linked app only; each chat starts at the oldest message this \
             computer holds, and the oldest of them all is at this gap's end"
        };
        if room.is_none() || span.since.is_none_or(|since| since < oldest) {
            gaps.push(gap(span.since, oldest.min(span.until), reason));
        }
        if saved_at + SAVED_FRESH_MS < span.until {
            let since = span.since.map_or(*saved_at, |since| since.max(*saved_at));
            gaps.push(gap(
                Some(since),
                span.until,
                "RocketVibe last saved this WhatsApp account at the start of this gap; messages since then appear \
                 only if it was running and connected",
            ));
        }
        gaps
    }

    pub async fn page(&self, room: &ReadRoom, span: Span, cursor: Option<&str>) -> Result<Chunk, Fault> {
        let rid = room.row.rid.as_str();
        match self {
            Self::Engine { sync, .. } => sync
                .range_page(rid, &room.row.kind, span.since, span.until, cursor)
                .await
                .map(|page| Chunk::of(rid, page))
                .map_err(|e| Fault::from(&e)),
            Self::Vibez(vibez) => vibez.page(rid, span, cursor).await,
            Self::WhatsApp { .. } => Ok(Chunk { rows: self.local(rid, span)?, ..Default::default() }),
        }
    }

    pub async fn thread(&self, rid: &str, thread: &str, span: Span) -> Result<Chunk, Fault> {
        match self {
            Self::Engine { sync, .. } => sync
                .range_thread(rid, thread, span.since, span.until)
                .await
                .map(|page| Chunk::of(rid, page))
                .map_err(|e| Fault::from(&e)),
            Self::Vibez(vibez) => vibez.thread(rid, thread, span).await,
            Self::WhatsApp { .. } => Ok(Chunk::default()),
        }
    }

    /// Whether replies to threads older than a range are missing from the
    /// rooms' own pages.
    pub fn threads_apart(&self) -> bool {
        match self {
            Self::Engine { sync, .. } => sync.threads_apart(),
            Self::Vibez(_) => true,
            Self::WhatsApp { .. } => false,
        }
    }

    /// The followed threads begun before `since` and answered since.
    pub async fn followed(&self, since: i64, cursor: Option<&str>) -> Result<Chunk, Fault> {
        match self {
            Self::Engine { sync, .. } => sync
                .followed_threads(since, cursor)
                .await
                .map(|page| Chunk { threads: page.threads, next: page.next, ..Default::default() })
                .map_err(|e| Fault::from(&e)),
            Self::Vibez(vibez) => vibez.followed(since, cursor).await,
            Self::WhatsApp { .. } => Ok(Chunk::default()),
        }
    }

    /// The messages this computer holds, as the app last stored them.
    pub fn local(&self, rid: &str, span: Span) -> Result<Vec<MessageRow>, Fault> {
        let since = span.since.unwrap_or(0);
        match self {
            Self::Engine { disk, .. } => Ok(disk.read(Store::snapshot)?.messages_between(rid, since, span.until)),
            Self::Vibez(vibez) => {
                let store = vibez.copy()?;
                let held = store.messages_between(rid, since, span.until).map_err(|_| NO_STORE)?;
                vibez.shown(&store, rid, held.into_iter().map(|row| row.id).collect())
            }
            Self::WhatsApp { saved, .. } => {
                let of_room = saved.messages.values().filter(|m| m.chat == rid && span.holds(m.ts));
                Ok(of_room.map(|m| saved.presentation(m)).collect())
            }
        }
    }

    /// My messages the server has not taken yet. WhatsApp keeps them with the others.
    pub fn unsent(&self, rid: &str) -> Result<Vec<MessageRow>, Fault> {
        match self {
            Self::Engine { disk, .. } => Ok(disk.read(Store::snapshot)?.unsent(rid)),
            Self::Vibez(vibez) => {
                let held = vibez.copy()?.messages_between(rid, 0, i64::MAX).map_err(|_| NO_STORE)?;
                let unsent = held.into_iter().filter(|row| row.status.is_some());
                Ok(unsent.map(|row| row.presentation(rid, &vibez.uid)).collect())
            }
            Self::WhatsApp { .. } => Ok(Vec::new()),
        }
    }

    pub async fn search(&self, rid: &str, text: &str) -> Result<Vec<MessageRow>, Fault> {
        match self {
            Self::Engine { sync, .. } => {
                let hits = sync.search(rid, text).await.map_err(|e| Fault::from(&e))?;
                Ok(hits.iter().map(MessageRow::from).collect())
            }
            Self::Vibez(vibez) => vibez.search(rid, text).await,
            Self::WhatsApp { .. } => {
                let mut rows = self.local(rid, Span { since: None, until: i64::MAX })?;
                let text = text.to_lowercase();
                rows.retain(|row| row.text.as_ref().is_some_and(|held| held.to_lowercase().contains(&text)));
                rows.sort_by(|a, b| (b.ts, &b.id).cmp(&(a.ts, &a.id)));
                Ok(rows)
            }
        }
    }
}

fn fault(e: native::Error) -> Fault {
    match e.code() {
        "session_rejected" => Fault::SignedOut,
        "server_identity_changed" => MOVED,
        _ => match &e {
            native::Error::Local(_) => NO_STORE,
            native::Error::Protocol(_) => Fault::Failed(0),
            native::Error::Network(_) => Fault::from(&native::rest_error(e)),
        },
    }
}

fn instant(at: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(at).ok().map(|at| at.timestamp_millis())
}

impl Vibez {
    fn copy(&self) -> Result<Arc<NativeStore>, Fault> {
        self.disk.read(|path| NativeStore::copy_of(path, self.identity.clone()))
    }

    async fn refresh(&self) -> Result<(), Fault> {
        let discovery = self.client.discover().await.map_err(|e| fault(e.into()))?;
        native::check(&self.identity, &discovery).map_err(fault)?;
        let snapshot = self.client.snapshot().await.map_err(|e| fault(e.into()))?;
        self.store.snapshot(&snapshot).map_err(|_| NO_STORE)
    }

    fn rooms(&self) -> Result<Vec<ReadRoom>, native::Error> {
        let mut rooms = Vec::new();
        for room in self.store.rooms()? {
            let (unread, mentions, alert) = native::read_presentation::badges(room.read_state.as_deref());
            let read_only = self.store.room_access(&room.id)?.is_some_and(|access| !access.can_send);
            let peer = self.store.direct_peer(&room.id)?;
            let row = native::profiles::room_row(&self.store, room, peer.as_ref())?;
            let row = crate::store::RoomRow { unread, mentions, alert, read_only, ..row };
            rooms.push(ReadRoom { row, hidden: false, quiet: None });
        }
        Ok(rooms)
    }

    fn shown(&self, store: &NativeStore, rid: &str, ids: Vec<String>) -> Result<Vec<MessageRow>, Fault> {
        let rows = store.selected_messages(&ids).map_err(|_| NO_STORE)?;
        Ok(rows.into_iter().map(|row| row.presentation(rid, &self.uid)).collect())
    }

    fn rows(&self, rid: &str, span: Span, messages: &[rv_protocol::Message]) -> Result<Vec<MessageRow>, Fault> {
        if messages.iter().any(|m| m.room_id != rid) {
            return Err(Fault::Failed(0));
        }
        self.store.ingest(messages).map_err(|_| NO_STORE)?;
        let within = messages.iter().filter(|m| instant(&m.created_at).is_some_and(|at| span.holds(at)));
        self.shown(&self.store, rid, within.map(|m| m.id.clone()).collect())
    }

    async fn page(&self, rid: &str, span: Span, before: Option<&str>) -> Result<Chunk, Fault> {
        let page = self.client.history(rid, before).await.map_err(|e| fault(e.into()))?;
        let reached = page.messages.last().and_then(|m| instant(&m.created_at));
        let older = page.has_more && reached.is_some_and(|at| span.since.is_none_or(|since| at >= since));
        let answered = |m: &&rv_protocol::Message| {
            let last = m.thread.as_ref().filter(|t| t.replies != "0").and_then(|t| t.last_reply_at.as_deref());
            instant(&m.created_at).is_some_and(|at| span.holds(at))
                && last.and_then(instant).is_some_and(|at| span.since.is_none_or(|since| at >= since))
        };
        Ok(Chunk {
            rows: self.rows(rid, span, &page.messages)?,
            threads: page.messages.iter().filter(answered).map(|m| (rid.to_owned(), m.id.clone())).collect(),
            next: page.messages.last().filter(|_| older).map(|m| m.position.clone()),
            reached,
            withheld: false,
        })
    }

    /// The replies not sent to the room as well: its own pages hold those.
    async fn thread(&self, rid: &str, root: &str, span: Span) -> Result<Chunk, Fault> {
        let mut rows = Vec::new();
        let mut before: Option<String> = None;
        for _ in 0..THREAD_PAGES {
            let page = self.client.thread(root, before.as_deref()).await.map_err(|e| fault(e.into()))?;
            if page.root.room_id != rid {
                return Err(Fault::Failed(0));
            }
            let oldest = page.messages.last().map(|m| (m.position.clone(), instant(&m.created_at)));
            let apart: Vec<_> = page.messages.into_iter().filter(|m| !m.also_in_room).collect();
            rows.extend(self.rows(rid, span, &apart)?);
            match oldest {
                Some((position, at)) if page.has_more && at.is_some_and(|at| span.since.is_none_or(|s| at >= s)) => {
                    before = Some(position);
                }
                _ => return Ok(Chunk { rows, ..Default::default() }),
            }
        }
        Ok(Chunk { rows, withheld: true, ..Default::default() })
    }

    async fn followed(&self, since: i64, cursor: Option<&str>) -> Result<Chunk, Fault> {
        let page = self.client.thread_inbox(false, cursor).await.map_err(|e| fault(e.into()))?;
        let answered = |at: &str| instant(at).is_some_and(|at| at >= since);
        let more = page.threads.last().is_some_and(|t| answered(&t.last_reply_at));
        let old = page.threads.iter().filter(|t| answered(&t.last_reply_at) && !answered(&t.root.created_at));
        Ok(Chunk {
            threads: old.map(|t| (t.room_id.clone(), t.root.id.clone())).collect(),
            next: page.next.filter(|_| more),
            ..Default::default()
        })
    }

    async fn search(&self, rid: &str, text: &str) -> Result<Vec<MessageRow>, Fault> {
        let state = self.store.read_state(rid).map_err(|_| NO_STORE)?;
        let membership = state.and_then(|s| s.membership_version).ok_or(Fault::Failed(0))?;
        let page = self.client.search_messages(rid, text, None).await.map_err(|e| fault(e.into()))?;
        let hits = native::search::present(page, rid, &membership).map_err(fault)?;
        Ok(hits.iter().map(MessageRow::from).collect())
    }
}
