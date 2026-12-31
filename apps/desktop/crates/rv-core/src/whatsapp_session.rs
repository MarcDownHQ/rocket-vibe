//! A WhatsApp account as the apps hold it: the helper kept alive (restarted
//! with back-off, its state lock waited for), the conversations and timeline
//! built from its snapshot, notifications, sends whose text comes back only
//! when it provably never left, and the end of the link (unlinked from the
//! phone, or here).
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use tokio::sync::{broadcast, watch};

use crate::notify::Incoming;
use crate::session::{Connection, SessionInfo};
use crate::store::RoomRow;
use crate::timeline::Display;
use crate::whatsapp::{self, Connector, Runner, Snapshot, WireMessage};

/// Fetches (or makes, when no state exists yet) the key of a keychain entry.
pub type KeySource =
    Arc<dyn Fn(String, bool) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send>> + Send + Sync>;

/// Messages older than this when the helper connected were missed offline:
/// listed, not notified.
const NOTIFY_WINDOW_MS: i64 = 120_000;
/// A message arriving this long after it was written waited for the
/// connection to come back.
const LATE_MS: i64 = 30_000;
const RESTART_MAX: Duration = Duration::from_secs(60);

/// A WhatsApp call to carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaTarget {
    /// The call ringing here, by id.
    Incoming(String),
    /// A person to call, by JID.
    Outgoing(String),
    Group {
        chat: String,
        members: Vec<String>,
    },
}

/// What the account tells beyond its revisions.
#[derive(Debug, Clone)]
pub enum Notice {
    Incoming(Box<Incoming>),
    /// The device is no longer linked (removed from the phone, or another
    /// account behind its state): the account is over.
    Expired,
    /// A call rings: its caller's name comes along.
    Ring(whatsapp::WaCall, String),
    /// That call stopped ringing (ended, declined, answered elsewhere).
    RingEnded(String),
}

/// Connectors a sign-in already started, waiting for their account to adopt
/// them instead of starting a second helper on the same state.
fn handoffs() -> &'static Mutex<HashMap<String, Arc<Connector>>> {
    static HANDOFFS: OnceLock<Mutex<HashMap<String, Arc<Connector>>>> = OnceLock::new();
    HANDOFFS.get_or_init(Mutex::default)
}
pub fn handoff(state: &str, connector: Arc<Connector>) {
    handoffs().lock().unwrap_or_else(|p| p.into_inner()).insert(state.to_owned(), connector);
}

#[derive(Default)]
struct Local {
    /// WhatsApp ids already seen (the part after the chat): not notified again,
    /// whatever re-keying or replay brings them back.
    seen: Option<HashSet<String>>,
    /// Albums already notified: their other photos and videos are not.
    albums: HashSet<String>,
    loaded_at: i64,
    /// Messages a gap in the connection delayed, announced together once the
    /// replay settles, and when the first of them came.
    late: Vec<(i64, Incoming)>,
    late_since: Option<std::time::Instant>,
    /// One send in flight per chat: (id, text).
    pending: BTreeMap<String, (String, String)>,
    /// Sends of a helper that was replaced, settled once the new one replayed.
    orphans: BTreeMap<String, (String, String)>,
    /// Texts of sends that never left, to give back as drafts.
    returned: Vec<(String, String)>,
    /// Sends whose outcome the helper's exit left unknown.
    uncertain: usize,
    /// The last read sent: the chat, its count, how many messages from
    /// someone else it holds and the newest of them. A new message brings the
    /// same count back (1 again) and must be read again.
    read_sent: Option<(String, u32, usize, String)>,
    rooms: Option<(u64, Arc<Vec<RoomRow>>)>,
    drafts: HashMap<String, String>,
    expired: bool,
    /// Conversations started here with no message yet: (name, when opened).
    started: BTreeMap<String, (String, i64)>,
    /// The chat I last said I type in, and when (re-said every few seconds).
    typing_sent: Option<(String, std::time::Instant)>,
    /// Whether I last said I am online.
    available: bool,
    /// The calls already said to ring.
    ringing: HashSet<String>,
}

/// WhatsApp's typing fades unless repeated: re-said this often while typing.
const TYPING_REPEAT: Duration = Duration::from_secs(8);

pub struct WaSession {
    pub info: SessionInfo,
    state: String,
    connector: Mutex<Option<Arc<Connector>>>,
    local: Mutex<Local>,
    revisions: watch::Sender<u64>,
    notices: broadcast::Sender<Notice>,
    closed: AtomicBool,
}

fn place_chat(s: &Snapshot, mut row: RoomRow) -> RoomRow {
    row.favorite = s.favorites.contains(&row.rid);
    if s.archived.contains(&row.rid) {
        row.group_id = Some(crate::rooms::WHATSAPP_ARCHIVE.into());
        row.group_name = Some(crate::i18n::t("rooms.section_archived").into());
    } else {
        row.unread = i64::from(s.unread.get(&row.rid).copied().unwrap_or(0));
        row.alert = row.unread > 0;
    }
    row
}

/// The conversations that hold a message, in no order.
pub(crate) fn chat_rows(s: &Snapshot) -> Vec<RoomRow> {
    let mut last: BTreeMap<&str, &WireMessage> = BTreeMap::new();
    for m in s.messages.values() {
        let entry = last.entry(m.chat.as_str()).or_insert(m);
        if (m.ts, &m.id) > (entry.ts, &entry.id) {
            *entry = m;
        }
    }
    let row = |m: &WireMessage| {
        let group = m.chat.ends_with("@g.us");
        place_chat(
            s,
            RoomRow {
                rid: m.chat.clone(),
                kind: if group { "p" } else { "d" }.into(),
                name: s.chat_name(m),
                last_message: Some(m.words().replace('\n', " ")),
                last_ts: m.ts,
                last_author: group.then(|| s.presentation(m).author.unwrap_or_default()),
                // Moves when the photo does, so a changed photo redraws its row.
                avatar_etag: s.avatars.get(&m.chat).map(|photo| format!("{}:{:p}", photo.len(), photo.as_ptr())),
                ..Default::default()
            },
        )
    };
    last.into_values().map(row).collect()
}

impl WaSession {
    /// Starts the account's helper in the background; returns at once. Must
    /// run inside a tokio runtime.
    pub fn start(info: SessionInfo, runner: Runner, data_dir: PathBuf, keys: KeySource) -> Arc<Self> {
        let state = whatsapp::state_id(&info.base_url).unwrap_or_default().to_owned();
        let this = Arc::new(Self {
            info,
            state,
            connector: Mutex::default(),
            local: Mutex::default(),
            revisions: watch::Sender::new(0),
            notices: broadcast::channel(64).0,
            closed: AtomicBool::new(false),
        });
        tokio::spawn(run(Arc::downgrade(&this), runner, data_dir, keys));
        this
    }
    fn local(&self) -> std::sync::MutexGuard<'_, Local> {
        self.local.lock().unwrap_or_else(|p| p.into_inner())
    }
    pub fn connector(&self) -> Option<Arc<Connector>> {
        self.connector.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
    pub fn snapshot(&self) -> Snapshot {
        self.connector().map(|c| c.snapshot()).unwrap_or_default()
    }
    /// A revision per change of what the account shows.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.revisions.subscribe()
    }
    pub fn notices(&self) -> broadcast::Receiver<Notice> {
        self.notices.subscribe()
    }
    fn bump(&self) {
        self.revisions.send_modify(|r| *r += 1);
    }
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
    /// Stops the helper, keeping the link: the account comes back as it was.
    pub fn shutdown(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Some(connector) = self.connector() {
            connector.stop();
        }
        self.bump();
    }
    /// Waits, up to `limit`, for the helper to checkpoint and exit.
    pub async fn exited(&self, limit: Duration) {
        let Some(connector) = self.connector() else { return };
        let mut changes = connector.subscribe();
        let _ = tokio::time::timeout(limit, async {
            while !connector.exited() {
                if changes.changed().await.is_err() {
                    return;
                }
            }
        })
        .await;
    }
    pub fn connection(&self) -> Connection {
        match self.snapshot().state.as_str() {
            "connected" => Connection::Online,
            "connecting" | "paired" | "loaded" => Connection::Connecting,
            _ if self.connector().is_none() && !self.is_closed() => Connection::Connecting,
            _ => Connection::Offline,
        }
    }
    /// Unlinks the device from the account (the phone forgets it), then ends.
    /// A failure keeps the account: removing it here alone is not an unlink.
    /// A link that already ended (state gone, logged out from the phone) has
    /// nothing left to unlink and succeeds.
    pub async fn unlink(&self) -> Result<(), String> {
        if self.local().expired {
            self.closed.store(true, Ordering::SeqCst);
            if let Some(connector) = self.connector() {
                connector.stop();
            }
            return Ok(());
        }
        let connector = self.connector().ok_or("connector_unavailable")?;
        let mut changes = connector.subscribe();
        connector.logout()?;
        let outcome = tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let s = connector.snapshot();
                if s.state == "logged_out" {
                    return Ok(());
                }
                if s.error.as_deref() == Some("logout_failed") || s.exited {
                    return Err("logout_failed".to_owned());
                }
                if changes.changed().await.is_err() {
                    return Err("logout_failed".to_owned());
                }
            }
        })
        .await
        .unwrap_or_else(|_| Err("logout_failed".into()));
        if outcome.is_ok() {
            self.closed.store(true, Ordering::SeqCst);
            self.local().expired = true;
        }
        outcome
    }

    /// The conversations, newest activity first, as the room list draws them.
    pub fn room_rows(&self) -> Arc<Vec<RoomRow>> {
        let s = self.snapshot();
        if let Some((revision, rows)) = &self.local().rooms
            && *revision == s.revision
        {
            return rows.clone();
        }
        let mut rows = chat_rows(&s);
        let listed: HashSet<&str> = rows.iter().map(|r| r.rid.as_str()).collect();
        let started: Vec<RoomRow> = self
            .local()
            .started
            .iter()
            .filter(|(chat, _)| !listed.contains(chat.as_str()))
            .map(|(chat, (name, at))| {
                place_chat(
                    &s,
                    RoomRow {
                        rid: chat.clone(),
                        kind: if chat.ends_with("@g.us") { "p" } else { "d" }.into(),
                        name: s.name_of(chat).map(str::to_owned).unwrap_or_else(|| name.clone()),
                        last_ts: *at,
                        avatar_etag: s.avatars.get(chat).map(|photo| format!("{}:{:p}", photo.len(), photo.as_ptr())),
                        ..Default::default()
                    },
                )
            })
            .collect();
        rows.extend(started);
        rows.sort_by(|a, b| b.last_ts.cmp(&a.last_ts).then(a.rid.cmp(&b.rid)));
        let rows = Arc::new(rows);
        self.local().rooms = Some((s.revision, rows.clone()));
        rows
    }
    /// A chat's messages as the timeline draws them; my latest settled
    /// message says how far it went, an uncertain one says so.
    pub fn timeline(&self, chat: &str) -> Vec<Display> {
        let s = self.snapshot();
        let mut messages: Vec<&WireMessage> = s.messages.values().filter(|m| m.chat == chat).collect();
        messages.sort_by_key(|m| (m.ts, &m.id));
        let receipt = messages
            .iter()
            .rev()
            .find(|m| m.mine && m.status.is_empty() && !m.deleted)
            .map(|m| (m.id.clone(), m.receipt.clone()));
        let mut rows = crate::timeline::group(messages.into_iter().map(|m| s.presentation(m)).collect());
        for row in &mut rows {
            if row.row.outbox_status.as_deref() == Some("uncertain") {
                row.seen = Some(crate::i18n::t("wa.send_uncertain").into());
            } else if let Some((id, state)) = &receipt
                && *id == row.row.id
                && !state.is_empty()
            {
                row.seen = Some(crate::i18n::t(&format!("wa.{state}")).into());
            }
        }
        rows
    }
    /// A chat's "Media and files", newest first, all in one page.
    pub fn room_files(&self, chat: &str) -> crate::room_files::RoomFilePage {
        let s = self.snapshot();
        let mut files: Vec<_> = s
            .messages
            .values()
            .filter(|m| m.chat == chat)
            .filter_map(|m| crate::whatsapp::room_file(m, s.presentation(m).author.unwrap_or_default()))
            .collect();
        files.sort_by(|a, b| b.ts.cmp(&a.ts).then_with(|| b.id.cmp(&a.id)));
        crate::room_files::RoomFilePage { files, next: None }
    }
    /// A message's attachment as a local file, fetched on first use.
    pub async fn download(&self, id: &str) -> Result<PathBuf, String> {
        let connector = self.connector().ok_or("not_connected")?;
        connector.download(id.to_owned()).await
    }
    pub async fn call_members(&self, chat: String) -> Result<Vec<whatsapp::Person>, String> {
        let people = self.connector().ok_or("not_connected")?.call_members(chat).await?;
        if people.is_empty() {
            return Err("no_participants".into());
        }
        Ok(people)
    }
    /// People and groups to start a conversation with.
    pub async fn search(&self, text: &str) -> Result<Vec<whatsapp::Person>, String> {
        let connector = self.connector().ok_or("not_connected")?;
        connector.search(text.to_owned()).await
    }
    /// A person as the profile dialog shows them: their number for a username,
    /// their about for a bio. WhatsApp shares no presence nor role here.
    pub async fn profile(&self, jid: &str) -> Result<crate::info::Profile, String> {
        let connector = self.connector().ok_or("not_connected")?;
        Ok(profile_of(connector.profile(jid.to_owned()).await?))
    }

    /// The engine's export of `chat` to the file `path`, its id and its frames.
    pub fn export(
        &self,
        chat: &str,
        path: &str,
        media: bool,
    ) -> Result<(String, tokio::sync::mpsc::UnboundedReceiver<whatsapp::ExportFrame>), String> {
        let connector = self.connector().ok_or("not_connected")?;
        connector.export(chat.to_owned(), path.to_owned(), media)
    }

    pub fn export_cancel(&self, id: &str) {
        if let Some(connector) = self.connector() {
            let _ = connector.export_cancel(id.to_owned());
        }
    }
    /// A conversation opened before its first message: listed until it has one.
    pub fn start_chat(&self, jid: &str, name: &str) {
        if whatsapp::state_id(jid).is_some() || !jid.contains('@') {
            return;
        }
        let now = chrono::Utc::now().timestamp_millis();
        self.local().started.entry(jid.to_owned()).or_insert_with(|| (name.to_owned(), now));
        self.local().rooms = None;
        self.bump();
    }
    /// Who types in a chat now, by name.
    pub fn typing(&self, chat: &str) -> Vec<String> {
        self.snapshot().typing_names(chat)
    }
    /// My typing in a chat: said when it starts and every few seconds while it
    /// lasts, and once when it stops.
    pub fn set_typing(&self, chat: &str, composing: bool) {
        let Some(connector) = self.connector() else { return };
        let mut local = self.local();
        let current = local.typing_sent.as_ref().is_some_and(|(c, _)| c == chat);
        if composing {
            let fresh = local.typing_sent.as_ref().is_some_and(|(c, at)| c == chat && at.elapsed() < TYPING_REPEAT);
            if !fresh && connector.set_typing(chat.to_owned(), true).is_ok() {
                local.typing_sent = Some((chat.to_owned(), std::time::Instant::now()));
            }
        } else if current {
            local.typing_sent = None;
            let _ = connector.set_typing(chat.to_owned(), false);
        }
    }
    /// Online while the app shows this account in front, offline otherwise.
    pub fn set_available(&self, available: bool) {
        // Said once connected; a reconnection says it again.
        let Some(connector) = self.connector().filter(|c| c.state() == "connected") else { return };
        let mut local = self.local();
        if local.available != available && connector.set_presence(available).is_ok() {
            local.available = available;
        }
    }
    /// Carries a WhatsApp call on `voice` (the sidecar opens its video itself): answers the call ringing
    /// as `call` (`Incoming`) or calls a person (`Outgoing`), then runs it until it
    /// ends or the voice session is left. `Ok` once the engine opened its audio.
    pub async fn carry_call(
        self: &Arc<Self>,
        voice: &crate::voice::VoiceController,
        call: WaTarget,
        label: &str,
    ) -> Result<(), String> {
        let attempt = voice.attempt();
        let connector =
            self.connector().filter(|c| c.state() == "connected").ok_or_else(|| "not_connected".to_owned())?;
        let mut frames = connector.call_frames();
        let (mut id, peer) = match &call {
            WaTarget::Incoming(id) => {
                let from = connector.snapshot().calls.get(id).map(|c| c.from.clone()).unwrap_or_default();
                connector.accept_call(id.clone())?;
                (id.clone(), from)
            }
            WaTarget::Group { chat, members } => {
                let asked = format!("rv-{}", crate::teams::calling::random_id());
                connector.group_call(asked.clone(), chat.clone(), members.clone())?;
                (asked, chat.clone())
            }
            WaTarget::Outgoing(chat) => {
                let asked = format!("rv-{}", crate::teams::calling::random_id());
                connector.place_call(asked.clone(), chat.clone())?;
                (asked, chat.clone())
            }
        };
        let (address, group) = tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let frame = frames.recv().await.map_err(|_| "engine_gone".to_owned())?;
                if frame.id != id {
                    continue;
                }
                match frame.state.as_str() {
                    "placed" => id = frame.audio.clone(),
                    "connecting" => return Ok((frame.audio.clone(), frame.members.is_some())),
                    "ended" => {
                        return Err(if frame.reason.is_empty() { "ended".to_owned() } else { frame.reason.clone() });
                    }
                    _ => {}
                }
            }
        })
        .await
        .map_err(|_| "no_answer".to_owned())??;
        if voice.left(attempt) {
            let _ = connector.hangup_call(id);
            return Err("left".to_owned());
        }
        if let Err(e) = voice.connect_pcm(label, &address).await {
            let _ = connector.hangup_call(id.clone());
            return Err(format!("{e}"));
        }
        let name = self.chat_name(&peer);
        if !group && matches!(call, WaTarget::Incoming(_)) {
            voice
                .remote_roster(vec![rv_voice_protocol::RemoteMember {
                    id: peer.clone(),
                    name: name.clone(),
                    muted: false,
                }])
                .await;
        }
        let voice = voice.clone();
        let session = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut changes = voice.changes();
            let mut muted = !voice.snapshot().microphone;
            if voice.left(attempt) {
                let _ = connector.hangup_call(id);
                return;
            }
            loop {
                tokio::select! {
                    frame = frames.recv() => {
                        let frame = match frame {
                            Ok(frame) => frame,
                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(broadcast::error::RecvError::Closed) => {
                                voice.remote_ended("connection_lost").await;
                                return;
                            }
                        };
                        if frame.id != id {
                            continue;
                        }
                        match frame.state.as_str() {
                            "roster" if group => {
                                if let (Some(members), Some(session)) = (&frame.members, session.upgrade()) {
                                    let roster = members.iter().map(|id| rv_voice_protocol::RemoteMember {
                                        id: id.clone(), name: session.chat_name(id), muted: false,
                                    }).collect();
                                    voice.remote_roster(roster).await;
                                }
                            }
                            "active" if !group => {
                                let member = rv_voice_protocol::RemoteMember { id: peer.clone(), name: name.clone(), muted: false };
                                voice.remote_roster(vec![member]).await;
                            }
                            "ended" => {
                                voice.remote_ended("remote_ended").await;
                                return;
                            }
                            _ => {}
                        }
                    }
                    change = changes.recv() => {
                        let snapshot = voice.snapshot();
                        if change.is_err() || snapshot.ended.is_some() {
                            let _ = connector.hangup_call(id.clone());
                            return;
                        }
                        let now = !snapshot.microphone;
                        if now != muted {
                            muted = now;
                            let _ = connector.mute_call(id.clone(), muted);
                        }
                    }
                }
            }
        });
        Ok(())
    }

    /// Declines a call ringing here.
    pub fn reject_call(&self, id: &str) {
        if let Some(connector) = self.connector() {
            let _ = connector.reject_call(id.to_owned());
        }
    }
    pub fn chat_name(&self, chat: &str) -> String {
        let s = self.snapshot();
        s.name_of(chat).map(str::to_owned).unwrap_or_else(|| whatsapp::fallback_name(chat))
    }
    /// A photo's JPEG bytes, by JID.
    pub fn photo(&self, jid: &str) -> Option<Arc<[u8]>> {
        self.snapshot().avatars.get(jid).cloned()
    }

    /// Sends a text; one send in flight per chat.
    pub fn send(&self, chat: &str, text: &str, reply: Option<String>) -> Result<(), String> {
        if self.local().pending.contains_key(chat) {
            return Err("send_pending".into());
        }
        let connector = self.connector().ok_or("not_connected")?;
        let id = connector.send(chat.to_owned(), text.to_owned(), reply)?;
        self.local().pending.insert(chat.to_owned(), (id, text.to_owned()));
        self.bump();
        Ok(())
    }
    /// Sends a file; one send in flight per chat, its caption given back if
    /// it never left.
    pub fn send_file(&self, file: whatsapp::OutgoingFile) -> Result<(), String> {
        let chat = file.chat.clone();
        if self.local().pending.contains_key(&chat) {
            return Err("send_pending".into());
        }
        let caption = file.caption.clone();
        let connector = self.connector().ok_or("not_connected")?;
        let id = connector.send_file(file)?;
        self.local().pending.insert(chat, (id, caption));
        self.bump();
        Ok(())
    }
    pub fn sending(&self, chat: &str) -> bool {
        self.local().pending.contains_key(chat)
    }
    /// Texts of sends that never left, to put back in their chat's composer.
    pub fn returned_drafts(&self) -> Vec<(String, String)> {
        std::mem::take(&mut self.local().returned)
    }
    /// How many sends a helper exit left unconfirmed since the last call.
    pub fn take_uncertain(&self) -> usize {
        std::mem::take(&mut self.local().uncertain)
    }
    pub fn favorites_editable(&self) -> bool {
        self.connector().is_some_and(|c| c.favorites_editable())
    }
    pub async fn set_favorite(&self, rid: String, present: bool) -> Result<(), String> {
        self.connector().ok_or("not_connected")?.set_favorite(rid, present).await
    }
    pub fn react(&self, id: &str, glyph: String) -> Result<(), String> {
        self.connector().ok_or("not_connected")?.react(id.to_owned(), glyph)
    }
    pub fn edit(&self, id: &str, text: String) -> Result<(), String> {
        self.connector().ok_or("not_connected")?.edit(id.to_owned(), text)
    }
    pub fn delete(&self, id: &str) -> Result<(), String> {
        self.connector().ok_or("not_connected")?.delete(id.to_owned())
    }
    /// Reads a chat once per unread state, when the account is connected.
    pub fn mark_read(&self, chat: &str) {
        let s = self.snapshot();
        let count = s.unread.get(chat).copied().unwrap_or(0);
        if count == 0 || s.state != "connected" {
            return;
        }
        // How many messages from others, beside the newest: a new one counts
        // even when it shares the newest's timestamp (WhatsApp's are whole
        // seconds), where the newest alone is decided by an arbitrary id.
        let others: Vec<&crate::whatsapp::WireMessage> =
            s.messages.values().filter(|m| m.chat == chat && !m.mine).collect();
        let newest =
            others.iter().max_by(|a, b| (a.ts, &a.id).cmp(&(b.ts, &b.id))).map(|m| m.id.clone()).unwrap_or_default();
        let key = Some((chat.to_owned(), count, others.len(), newest));
        if self.local().read_sent == key {
            return;
        }
        if let Some(connector) = self.connector()
            && connector.mark_read(chat.to_owned()).is_ok()
        {
            self.local().read_sent = key;
        }
    }
    pub fn draft(&self, chat: &str) -> String {
        self.local().drafts.get(chat).cloned().unwrap_or_default()
    }
    pub fn set_draft(&self, chat: &str, text: &str) {
        let mut local = self.local();
        if text.trim().is_empty() {
            local.drafts.remove(chat);
        } else {
            local.drafts.insert(chat.to_owned(), text.to_owned());
        }
    }
    /// What a WhatsApp chat offers, by the names `NativeSession::supports` uses.
    pub fn supports(feature: &str) -> bool {
        matches!(feature, "reply" | "react" | "edit" | "delete" | "read")
    }

    /// Settles the sends, notices new messages and the end of the link after a change.
    fn observe(&self, s: &Snapshot) {
        let mut notices = Vec::new();
        {
            let mut guard = self.local();
            let local = &mut *guard;
            if s.loaded {
                let orphans = std::mem::take(&mut local.orphans);
                for (chat, (id, text)) in orphans {
                    if !s.messages.contains_key(&format!("{chat}:{id}")) {
                        local.returned.push((chat, text));
                    }
                }
            }
            let pending = std::mem::take(&mut local.pending);
            for (chat, (id, text)) in pending {
                match s.messages.get(&format!("{chat}:{id}")) {
                    Some(m) if m.status != "sending" => {}
                    None if s.refused.as_deref() == Some(id.as_str()) || s.exited => local.returned.push((chat, text)),
                    Some(_) if s.exited => local.uncertain += 1,
                    _ => {
                        local.pending.insert(chat, (id, text));
                    }
                }
            }
            // The first replay is what was there before: seen, not notified.
            if s.loaded {
                match local.seen.as_mut() {
                    None => {
                        local.seen = Some(s.messages.values().map(|m| wa_id(&m.id).to_owned()).collect());
                        local.loaded_at = chrono::Utc::now().timestamp_millis();
                    }
                    Some(seen) => {
                        let loaded_at = local.loaded_at;
                        let now = chrono::Utc::now().timestamp_millis();
                        let mut late = Vec::new();
                        for m in s.messages.values() {
                            if !seen.insert(wa_id(&m.id).to_owned()) {
                                continue;
                            }
                            if s.archived.contains(&m.chat)
                                || m.mine
                                || m.deleted
                                || !m.status.is_empty()
                                || m.ts < loaded_at - NOTIFY_WINDOW_MS
                            {
                                continue;
                            }
                            if !m.album.is_empty() && !local.albums.insert(m.album.clone()) {
                                continue;
                            }
                            let row = s.presentation(m);
                            let incoming = Incoming {
                                rid: m.chat.clone(),
                                id: m.id.clone(),
                                author: row.author.unwrap_or_default(),
                                room_name: s.chat_name(m),
                                direct: !m.chat.ends_with("@g.us"),
                                body: Some(m.notification_words(&s.messages)),
                                mentions_me: false,
                                avatar: None,
                                image: None,
                            };
                            if m.ts < now - LATE_MS {
                                late.push((m.ts, incoming));
                            } else {
                                notices.push(Notice::Incoming(Box::new(incoming)));
                            }
                        }
                        if !late.is_empty() {
                            local.late_since.get_or_insert_with(std::time::Instant::now);
                            local.late.extend(late);
                        }
                    }
                }
            }
            for (id, call) in &s.calls {
                if local.ringing.insert(id.clone()) {
                    let name =
                        s.name_of(&call.from).map(str::to_owned).unwrap_or_else(|| whatsapp::fallback_name(&call.from));
                    notices.push(Notice::Ring(call.clone(), name));
                }
            }
            let ended: Vec<String> = local.ringing.iter().filter(|id| !s.calls.contains_key(*id)).cloned().collect();
            for id in ended {
                local.ringing.remove(&id);
                notices.push(Notice::RingEnded(id));
            }
            let unlinked = s.state == "logged_out"
                || s.qr.is_some()
                || s.account.as_ref().is_some_and(|(jid, _)| *jid != self.info.user_id);
            if unlinked && !local.expired {
                local.expired = true;
                notices.push(Notice::Expired);
            }
        }
        for notice in notices {
            let _ = self.notices.send(notice);
        }
        self.bump();
    }
    /// As if the helper had loaded at `ms`: a test's account linked long ago.
    #[doc(hidden)]
    pub fn loaded_since(&self, ms: i64) {
        self.local().loaded_at = ms;
    }

    /// How long until the delayed messages are announced, when there are any.
    fn late_wait(&self) -> Option<Duration> {
        let since = self.local().late_since?;
        Some(crate::missed::SETTLE.min(crate::missed::LONGEST.saturating_sub(since.elapsed())))
    }

    /// Announces the delayed messages still unread, one notification per conversation.
    fn announce_late(&self, s: &Snapshot) {
        let mut late = {
            let mut local = self.local();
            local.late_since = None;
            std::mem::take(&mut local.late)
        };
        late.sort_by_key(|(ts, _)| *ts);
        let unread = late
            .into_iter()
            .map(|(_, i)| i)
            .filter(|i| !s.archived.contains(&i.rid) && s.unread.get(&i.rid).is_some_and(|unread| *unread > 0));
        for incoming in crate::missed::gathered(unread) {
            let _ = self.notices.send(Notice::Incoming(Box::new(incoming)));
        }
    }

    fn replaced(&self) {
        let mut local = self.local();
        // A new helper starts offline, whatever the last one was told.
        local.available = false;
        local.typing_sent = None;
        let pending = std::mem::take(&mut local.pending);
        local.orphans.extend(pending);
        local.read_sent = None;
    }
}

/// A message's WhatsApp id, without its chat: stable when a LID is re-keyed.
fn wa_id(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, wa)| wa)
}

/// Keeps the helper running until the account closes or the link ends.
async fn run(weak: Weak<WaSession>, runner: Runner, data_dir: PathBuf, keys: KeySource) {
    let mut backoff = Duration::from_secs(2);
    loop {
        let Some(this) = weak.upgrade() else { return };
        if this.is_closed() || this.local().expired {
            return;
        }
        let adopted = handoffs().lock().unwrap_or_else(|p| p.into_inner()).remove(&this.state);
        let connector = match adopted {
            Some(connector) => Ok(connector),
            None => {
                let (path, entry) = whatsapp::state_location(&data_dir, &this.state);
                if !path.exists() {
                    // The state went away: nothing left to link with.
                    this.local().expired = true;
                    let _ = this.notices.send(Notice::Expired);
                    this.bump();
                    return;
                }
                match keys(entry, true).await {
                    Ok(key) => Connector::start(&runner, &path, key).await,
                    Err(e) => Err(e),
                }
            }
        };
        let connector = match connector {
            Ok(connector) => connector,
            Err(_) => {
                drop(this);
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(RESTART_MAX);
                continue;
            }
        };
        if this.is_closed() {
            connector.stop();
            return;
        }
        this.replaced();
        *this.connector.lock().unwrap_or_else(|p| p.into_inner()) = Some(connector.clone());
        let mut changes = connector.subscribe();
        drop(this);
        loop {
            let s = connector.snapshot();
            let Some(this) = weak.upgrade() else {
                connector.stop();
                return;
            };
            this.observe(&s);
            if s.state == "connected" {
                backoff = Duration::from_secs(2);
            }
            if s.exited || this.is_closed() {
                break;
            }
            let late = this.late_wait();
            drop(this);
            let changed = match late {
                Some(wait) => match tokio::time::timeout(wait, changes.changed()).await {
                    Ok(changed) => changed,
                    Err(_) => {
                        let Some(this) = weak.upgrade() else { continue };
                        this.announce_late(&connector.snapshot());
                        Ok(())
                    }
                },
                None => changes.changed().await,
            };
            if changed.is_err() {
                break;
            }
        }
        // Exited: wait for it to be over, then a new helper unless the account ended.
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(RESTART_MAX);
    }
}

fn profile_of(p: whatsapp::WaProfile) -> crate::info::Profile {
    let username = if p.phone.is_empty() { p.jid.split('@').next().unwrap_or_default().to_owned() } else { p.phone };
    crate::info::Profile {
        id: p.jid,
        username,
        name: Some(p.name).filter(|n| !n.is_empty()),
        presence: None,
        status_text: None,
        roles: Vec::new(),
        utc_offset: None,
        bio: Some(p.about).filter(|a| !a.is_empty()),
        avatar_etag: None,
        bot: false,
        bot_owner: None,
    }
}
