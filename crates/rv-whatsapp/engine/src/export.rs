//! A chat's whole history in WhatsApp's export format: what the engine holds,
//! then older pages asked from the phone until it has nothing older, kept in a
//! spool file of its own rather than in the capped cache.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{self, BufWriter, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::TimeZone;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use wacore::iq::abprops::{AbDefault, AbProp, web};
use wacore::proto_helpers::MessageExt as _;
use whatsapp_rust::Jid;
use whatsapp_rust::types::message::MessageInfo;
use whatsapp_rust::waproto::whatsapp as wa;

use crate::actions::{MAX_DOWNLOAD, create_private_dir, private_sibling};
use crate::archive::{DosTime, Zip};
use crate::content::{context_of, media_extension, media_file, text_of, valid_chat};
use crate::engine::{Engine, now, random_token};
use crate::projection::{Stored, cut_id};
use crate::receive::parse_web;
use crate::wire::{self, Command, Frame};

const fn int(prop: AbProp) -> i64 {
    match prop.default {
        AbDefault::Int(n) => n,
        _ => 0,
    }
}

/// WhatsApp Web's own page size, wait and back-off for on-demand history.
const PAGE: i64 = int(web::HISTORY_SYNC_ON_DEMAND_MESSAGE_COUNT);
const WAIT_MS: i64 = int(web::HISTORY_SYNC_ON_DEMAND_TIMEOUT_MS);
const FAILURE_LIMIT: i64 = int(web::HISTORY_SYNC_ON_DEMAND_FAILURE_LIMIT);
const COOLDOWN_MS: i64 = int(web::HISTORY_SYNC_ON_DEMAND_COOLDOWN_SEC) * 1000;
/// Unanswered requests in a row before an export gives up on the phone.
const TRIES: u32 = 3;

pub(crate) const PHONE_UNREACHABLE: &str = "phone_unreachable";
pub(crate) const NOT_CONNECTED: &str = "not_connected";
pub(crate) const HISTORY_UNAVAILABLE: &str = "history_unavailable";
pub(crate) const CANCELLED: &str = "cancelled";
pub(crate) const WRITE_FAILED: &str = "write_failed";

/// One message as the export writes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub key: String,
    pub ts: i64,
    pub mine: bool,
    /// `me`, or the sender's canonical JID; for a system line, who acted.
    pub sender: String,
    /// The name the message itself carried, when the names table knows none.
    pub author: String,
    pub text: String,
    pub kind: String,
    pub mime: String,
    pub file_name: String,
    pub size: i64,
    pub deleted: bool,
    /// WhatsApp's stub type for a system line, with its parameters.
    pub stub: i32,
    pub params: Vec<String>,
    pub edited_at: i64,
    #[serde(with = "wire::base64_bytes")]
    pub media: Vec<u8>,
}

impl Entry {
    pub(crate) fn from_stored(stored: &Stored) -> Self {
        let m = &stored.message;
        let key = cut_id(&m.id).map_or(m.id.as_str(), |(_, key)| key);
        Self {
            key: key.to_owned(),
            ts: m.ts,
            mine: m.mine,
            sender: m.sender.clone(),
            author: m.author.clone(),
            text: if m.deleted {
                String::new()
            } else {
                m.text.clone()
            },
            kind: m.kind.clone(),
            mime: m.mime.clone(),
            file_name: m.file_name.clone(),
            size: m.size,
            deleted: m.deleted,
            media: if m.kind.is_empty() || m.deleted {
                Vec::new()
            } else {
                stored.media.clone()
            },
            ..Self::default()
        }
    }

    fn anchor(&self) -> Anchor {
        Anchor {
            key: self.key.clone(),
            mine: self.mine,
            ts: self.ts,
        }
    }
}

/// An edit or a revocation of a message, by whom and when.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    Edit {
        key: String,
        text: String,
        by: String,
        ts: i64,
    },
    Delete {
        key: String,
        by: String,
        group: bool,
    },
}

impl Change {
    fn key(&self) -> &str {
        match self {
            Change::Edit { key, .. } | Change::Delete { key, .. } => key,
        }
    }

    /// Applies to `e` when its author may; false when nothing changed.
    fn apply(&self, e: &mut Entry) -> bool {
        if e.deleted {
            return false;
        }
        match self {
            Change::Edit { text, by, ts, .. } => {
                if *by != e.sender || *ts < e.edited_at {
                    return false;
                }
                e.text = text.clone();
                e.edited_at = *ts;
            }
            Change::Delete { by, group, .. } => {
                if *by != e.sender && !group {
                    return false;
                }
                e.deleted = true;
                e.text.clear();
                e.media.clear();
            }
        }
        true
    }
}

/// An edit or revocation carried by a protocol message.
pub(crate) fn change_of(
    p: &wa::message::ProtocolMessage,
    by: &str,
    group: bool,
    ts: i64,
) -> Option<Change> {
    use wa::message::protocol_message::Type;
    let key = p
        .key
        .as_option()
        .and_then(|k| k.id.as_deref())
        .filter(|k| !k.is_empty())?
        .to_owned();
    match p.r#type {
        Some(Type::REVOKE) => Some(Change::Delete {
            key,
            by: by.to_owned(),
            group,
        }),
        Some(Type::MESSAGE_EDIT) => {
            let text = text_of(p.edited_message.as_option()?);
            (!text.is_empty()).then(|| Change::Edit {
                key,
                text: text.to_owned(),
                by: by.to_owned(),
                ts,
            })
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    Message(Box<Entry>),
    Change(Change),
}

/// A message as the phone knows it, to ask for what came before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Anchor {
    pub key: String,
    pub mine: bool,
    pub ts: i64,
}

impl Anchor {
    fn older_than(&self, other: &Anchor) -> bool {
        (self.ts, &self.key) < (other.ts, &other.key)
    }
}

/// What the phone said of the history left before its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    Unsaid,
    More,
    NoMore,
    NoAccess,
}

/// One on-demand answer for the chat.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Batch {
    pub session: Option<String>,
    pub items: Vec<Item>,
    /// The oldest message of the answer, shown or not.
    pub oldest: Option<Anchor>,
    pub end: End,
}

#[derive(Debug)]
pub(crate) enum Feed {
    Live(Item),
    Batch(Batch),
}

struct Slot {
    ts: i64,
    at: u64,
    len: u32,
}

/// The export's messages, one JSON record each in a file, with only an index
/// in memory: a chat of any size, deduplicated by message id.
pub(crate) struct Spool {
    file: File,
    end: u64,
    index: HashMap<String, Slot>,
    pending: HashMap<String, Change>,
    anchor: Option<Anchor>,
    oldest: i64,
}

impl Spool {
    pub(crate) fn create(path: &Path) -> io::Result<Self> {
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        Ok(Self {
            file: options.open(path)?,
            end: 0,
            index: HashMap::new(),
            pending: HashMap::new(),
            anchor: None,
            oldest: 0,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.index.len()
    }

    /// The oldest message seen, kept or not: where the next page starts.
    pub(crate) fn anchor(&self) -> Option<&Anchor> {
        self.anchor.as_ref()
    }

    /// The instant of the oldest message kept, in ms; 0 while none is.
    pub(crate) fn oldest_ts(&self) -> i64 {
        self.oldest
    }

    pub(crate) fn see(&mut self, anchor: Anchor) {
        if self.anchor.as_ref().is_none_or(|a| anchor.older_than(a)) {
            self.anchor = Some(anchor);
        }
    }

    pub(crate) fn apply(&mut self, item: Item) -> io::Result<()> {
        match item {
            Item::Message(e) => self.insert(*e),
            Item::Change(change) => match self.get(change.key())? {
                Some(mut e) => {
                    if change.apply(&mut e) {
                        self.put(&e)?;
                    }
                    Ok(())
                }
                None => {
                    let keep = match (self.pending.get(change.key()), &change) {
                        (Some(Change::Delete { .. }), Change::Edit { .. }) => false,
                        (Some(Change::Edit { ts: kept, .. }), Change::Edit { ts, .. }) => {
                            ts >= kept
                        }
                        _ => true,
                    };
                    if keep {
                        self.pending.insert(change.key().to_owned(), change);
                    }
                    Ok(())
                }
            },
        }
    }

    fn insert(&mut self, mut e: Entry) -> io::Result<()> {
        if e.key.is_empty() {
            return Ok(());
        }
        self.see(e.anchor());
        if let Some(mut kept) = self.get(&e.key)? {
            if e.deleted && !kept.deleted {
                kept.deleted = true;
                kept.text.clear();
                kept.media.clear();
                self.put(&kept)?;
            }
            return Ok(());
        }
        if let Some(change) = self.pending.remove(&e.key) {
            change.apply(&mut e);
        }
        self.put(&e)
    }

    fn put(&mut self, e: &Entry) -> io::Result<()> {
        let record = serde_json::to_vec(e).map_err(io::Error::other)?;
        let len = u32::try_from(record.len()).map_err(io::Error::other)?;
        self.file.seek(SeekFrom::Start(self.end))?;
        self.file.write_all(&record)?;
        let slot = Slot {
            ts: e.ts,
            at: self.end,
            len,
        };
        self.end += u64::from(len);
        if self.oldest == 0 || (e.ts > 0 && e.ts < self.oldest) {
            self.oldest = e.ts;
        }
        self.index.insert(e.key.clone(), slot);
        Ok(())
    }

    pub(crate) fn get(&mut self, key: &str) -> io::Result<Option<Entry>> {
        let Some(slot) = self.index.get(key) else {
            return Ok(None);
        };
        let mut record = vec![0; slot.len as usize];
        self.file.seek(SeekFrom::Start(slot.at))?;
        self.file.read_exact(&mut record)?;
        serde_json::from_slice(&record)
            .map(Some)
            .map_err(io::Error::other)
    }

    /// Every key, oldest message first.
    pub(crate) fn ordered(&self) -> Vec<String> {
        let mut keys: Vec<(i64, &String)> = self.index.iter().map(|(k, s)| (s.ts, k)).collect();
        keys.sort_unstable();
        keys.into_iter().map(|(_, k)| k.clone()).collect()
    }
}

/// Where older history comes from: the phone, or a fake in tests.
pub(crate) trait History {
    /// Whether another request may go out now.
    fn allowed(&self) -> bool;
    /// One request went unanswered.
    fn failed(&self);
    /// One request was answered.
    fn answered(&self);
    /// Asks for the page before `anchor`; the request's id once it left.
    async fn ask(&self, anchor: Option<&Anchor>) -> Option<String>;
}

pub(crate) struct Limits {
    pub wait: Duration,
    pub tries: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            wait: Duration::from_millis(WAIT_MS as u64),
            tries: TRIES,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Complete,
    Incomplete(&'static str),
    Cancelled,
    Failed,
}

async fn until_cancelled(cancel: &mut watch::Receiver<bool>) {
    if cancel.wait_for(|c| *c).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Asks for older pages until the phone has none, stops answering, or the
/// export is cancelled; live messages and answers land in `spool` meanwhile.
pub(crate) async fn page<H: History>(
    history: &H,
    spool: &mut Spool,
    feed: &mut mpsc::UnboundedReceiver<Feed>,
    cancel: &mut watch::Receiver<bool>,
    limits: &Limits,
    mut progress: impl FnMut(&Spool),
) -> Outcome {
    let mut misses = 0;
    loop {
        if *cancel.borrow() {
            return Outcome::Cancelled;
        }
        if !history.allowed() {
            return Outcome::Incomplete(PHONE_UNREACHABLE);
        }
        let before = spool.anchor().cloned();
        let asked = history.ask(before.as_ref()).await;
        let deadline = tokio::time::Instant::now() + limits.wait;
        let mut answer = None;
        while answer.is_none() {
            tokio::select! {
                _ = until_cancelled(cancel) => return Outcome::Cancelled,
                _ = tokio::time::sleep_until(deadline) => break,
                fed = feed.recv() => {
                    let Some(fed) = fed else { break };
                    let applied = match fed {
                        Feed::Live(item) => spool.apply(item),
                        Feed::Batch(batch) => {
                            let ours = asked.is_some()
                                && (batch.session.is_none() || batch.session == asked);
                            if ours {
                                answer = Some(batch.end);
                            }
                            if let Some(oldest) = batch.oldest {
                                spool.see(oldest);
                            }
                            batch.items.into_iter().try_for_each(|item| spool.apply(item))
                        }
                    };
                    if applied.is_err() {
                        return Outcome::Failed;
                    }
                }
            }
        }
        let moved = spool.anchor() != before.as_ref();
        let Some(end) = answer else {
            history.failed();
            misses += 1;
            if misses >= limits.tries {
                return Outcome::Incomplete(PHONE_UNREACHABLE);
            }
            continue;
        };
        history.answered();
        misses = 0;
        match end {
            End::NoMore => return Outcome::Complete,
            End::NoAccess => return Outcome::Incomplete(HISTORY_UNAVAILABLE),
            _ if moved => {}
            End::More => return Outcome::Incomplete(HISTORY_UNAVAILABLE),
            End::Unsaid => return Outcome::Complete,
        }
        progress(spool);
    }
}

/// `DD/MM/YYYY, HH:MM` in `tz`.
pub(crate) fn stamp<Tz: TimeZone>(tz: &Tz, ts: i64) -> String
where
    Tz::Offset: std::fmt::Display,
{
    tz.timestamp_millis_opt(ts)
        .earliest()
        .map(|d| d.format("%d/%m/%Y, %H:%M").to_string())
        .unwrap_or_default()
}

fn local_day<Tz: TimeZone>(tz: &Tz, ts: i64) -> String
where
    Tz::Offset: std::fmt::Display,
{
    tz.timestamp_millis_opt(ts)
        .earliest()
        .map(|d| d.format("%Y%m%d").to_string())
        .unwrap_or_default()
}

/// The system line of a stub WhatsApp shows in the timeline; none for the rest.
fn system_text(e: &Entry, actor: &str, name: &dyn Fn(&str) -> String) -> Option<String> {
    let list = || {
        e.params
            .iter()
            .map(|p| name(p))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let first = || e.params.first().cloned().unwrap_or_default();
    Some(match e.stub {
        20 => format!("{actor} created the group \"{}\"", first()),
        21 => format!("{actor} changed the subject to \"{}\"", first()),
        22 => format!("{actor} changed this group's icon"),
        24 => format!("{actor} changed the group description"),
        27 => format!("{actor} added {}", list()),
        28 => format!("{actor} removed {}", list()),
        31 => format!("{} joined using this group's invite link", list()),
        32 if e.params.is_empty() => format!("{actor} left"),
        32 => format!("{} left", list()),
        40 | 45 => "Missed voice call".to_owned(),
        41 | 46 => "Missed video call".to_owned(),
        _ => return None,
    })
}

/// Stub types `system_text` names people in.
fn names_people(stub: i32) -> bool {
    matches!(stub, 27 | 28 | 31 | 32)
}

/// One message in WhatsApp's export format, its last line ended; none for
/// what is not shown. `file` names its attachment in the archive.
pub(crate) fn render(
    e: &Entry,
    when: &str,
    author: &str,
    file: Option<&str>,
    name: &dyn Fn(&str) -> String,
) -> Option<String> {
    if e.stub != 0 && !e.deleted {
        return system_text(e, author, name).map(|t| format!("{when} - {t}\n"));
    }
    let body = if e.deleted {
        "This message was deleted".to_owned()
    } else if !e.kind.is_empty() {
        let shown = match file {
            Some(f) => format!("{f} (file attached)"),
            None => "<Media omitted>".to_owned(),
        };
        if e.text.is_empty() {
            shown
        } else {
            format!("{shown}\n{}", e.text)
        }
    } else if e.text.is_empty() {
        return None;
    } else {
        e.text.clone()
    };
    let body = body.replace("\r\n", "\n").replace('\r', "\n");
    Some(format!("{when} - {author}: {body}\n"))
}

/// A name the file systems the export lands on all accept.
pub(crate) fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        "chat".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Media file names within one archive: WhatsApp's `<KIND>-<day>-WA<NNNN>`,
/// a document under its own name, each name once.
#[derive(Default)]
pub(crate) struct MediaNames {
    counter: u32,
    used: HashSet<String>,
    last_counted: bool,
}

impl MediaNames {
    pub(crate) fn next(&mut self, kind: &str, mime: &str, file_name: &str, day: &str) -> String {
        let ext = media_extension(kind, mime, file_name);
        let name = if kind == "document" && !file_name.is_empty() {
            safe_name(file_name)
        } else {
            let prefix = match kind {
                "image" => "IMG",
                "video" | "gif" => "VID",
                "audio" => "AUD",
                "voice" => "PTT",
                "sticker" => "STK",
                _ => "DOC",
            };
            self.counter += 1;
            format!("{prefix}-{day}-WA{:04}{ext}", self.counter)
        };
        self.last_counted = !(kind == "document" && !file_name.is_empty());
        let mut unique = name.clone();
        let (stem, tail) = match name.rfind('.') {
            Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
            _ => (name.as_str(), ""),
        };
        let mut n = 2;
        while !self.used.insert(unique.clone()) {
            unique = format!("{stem} ({n}){tail}");
            n += 1;
        }
        unique
    }

    /// Gives back the last name, its attachment not written.
    pub(crate) fn undo(&mut self, name: &str) {
        self.used.remove(name);
        if self.last_counted {
            self.counter -= 1;
            self.last_counted = false;
        }
    }
}

struct Running {
    chat: String,
    feed: mpsc::UnboundedSender<Feed>,
    cancel: watch::Sender<bool>,
    asked: HashSet<String>,
}

/// The exports under way, and the unanswered requests that hold the next back.
#[derive(Default)]
pub(crate) struct Exports {
    running: Mutex<HashMap<String, Running>>,
    failures: Mutex<VecDeque<i64>>,
}

type Started = (mpsc::UnboundedReceiver<Feed>, watch::Receiver<bool>);

impl Exports {
    /// Registers an export; none when its id is taken. `first` runs when no
    /// other export is under way, before any can start.
    fn start(&self, id: &str, chat: &str, first: impl FnOnce()) -> Option<Started> {
        let mut running = self.running.lock().expect("exports");
        if id.is_empty() || running.contains_key(id) {
            return None;
        }
        if running.is_empty() {
            first();
        }
        let (feed, feed_rx) = mpsc::unbounded_channel();
        let (cancel, cancel_rx) = watch::channel(false);
        running.insert(
            id.to_owned(),
            Running {
                chat: chat.to_owned(),
                feed,
                cancel,
                asked: HashSet::new(),
            },
        );
        Some((feed_rx, cancel_rx))
    }

    fn finish(&self, id: &str) {
        self.running.lock().expect("exports").remove(id);
    }

    pub(crate) fn cancel(&self, id: &str) {
        if let Some(r) = self.running.lock().expect("exports").get(id) {
            r.cancel.send_replace(true);
        }
    }

    pub(crate) fn wants(&self, chat: &str) -> bool {
        let running = self.running.lock().expect("exports");
        !running.is_empty() && running.values().any(|r| r.chat == chat)
    }

    fn send(&self, chat: &str, feed: impl Fn() -> Feed) {
        for r in self.running.lock().expect("exports").values() {
            if r.chat == chat {
                let _ = r.feed.send(feed());
            }
        }
    }

    pub(crate) fn offer_message(&self, stored: &Stored) {
        if self.wants(&stored.message.chat) {
            let entry = Entry::from_stored(stored);
            self.send(&stored.message.chat, || {
                Feed::Live(Item::Message(Box::new(entry.clone())))
            });
        }
    }

    pub(crate) fn offer_change(&self, chat: &str, change: Option<Change>) {
        if let Some(change) = change
            && self.wants(chat)
        {
            self.send(chat, || Feed::Live(Item::Change(change.clone())));
        }
    }

    pub(crate) fn offer_batch(&self, chat: &str, batch: Batch) {
        self.send(chat, || Feed::Batch(batch.clone()));
    }

    fn allowed(&self, at: i64) -> bool {
        let mut failures = self.failures.lock().expect("failures");
        while failures.front().is_some_and(|t| at - t > COOLDOWN_MS) {
            failures.pop_front();
        }
        (failures.len() as i64) < FAILURE_LIMIT
    }

    fn failed(&self, at: i64) {
        self.failures.lock().expect("failures").push_back(at);
    }

    fn answered(&self) {
        self.failures.lock().expect("failures").clear();
    }

    fn asked(&self, id: &str, request: String) {
        if let Some(r) = self.running.lock().expect("exports").get_mut(id) {
            r.asked.insert(request);
        }
    }

    /// An on-demand answer to one of an export's requests that did not carry
    /// its chat: the phone had nothing for it.
    pub(crate) fn answered_without(&self, session: &str, chats: &HashSet<String>) {
        for r in self.running.lock().expect("exports").values() {
            if r.asked.contains(session) && !chats.contains(&r.chat) {
                let _ = r.feed.send(Feed::Batch(Batch {
                    session: Some(session.to_owned()),
                    items: Vec::new(),
                    oldest: None,
                    end: End::Unsaid,
                }));
            }
        }
    }
}

struct Phone<'a> {
    engine: &'a Engine,
    export: &'a str,
    chat: Jid,
}

impl History for Phone<'_> {
    fn allowed(&self) -> bool {
        self.engine.exports.allowed(now())
    }

    fn failed(&self) {
        self.engine.exports.failed(now());
    }

    fn answered(&self) {
        self.engine.exports.answered();
    }

    async fn ask(&self, anchor: Option<&Anchor>) -> Option<String> {
        let client = self.engine.ready()?;
        let (key, mine, ts) = anchor.map_or(("", false, now()), |a| (a.key.as_str(), a.mine, a.ts));
        match client
            .fetch_message_history(&self.chat, key, mine, ts, PAGE as i32)
            .await
        {
            Ok(request) => {
                self.engine.exports.asked(self.export, request.clone());
                Some(request)
            }
            Err(e) => {
                log::info!("history request failed: {e}");
                None
            }
        }
    }
}

enum Stop {
    Cancelled,
    Failed,
}

struct Written {
    missing: i64,
    lines: i64,
}

struct Done {
    path: String,
    messages: i64,
    complete: bool,
    reason: Option<&'static str>,
    missing: i64,
}

impl Done {
    fn failed(reason: &'static str) -> Self {
        Self {
            path: String::new(),
            messages: 0,
            complete: false,
            reason: Some(reason),
            missing: 0,
        }
    }
}

/// Names as the names table resolves them, asked once per person.
#[derive(Default)]
struct Names(HashMap<String, String>);

impl Names {
    async fn learn(&mut self, engine: &Engine, jid: &str) {
        if self.0.contains_key(jid) {
            return;
        }
        let alt = engine.alternate(jid).await;
        let name = engine.read_state(|p| p.name_of(jid, alt.as_deref()));
        self.0.insert(jid.to_owned(), name);
    }

    fn of(&self, jid: &str, fallback: &str) -> String {
        match self.0.get(jid).filter(|n| !n.is_empty()) {
            Some(name) => name.clone(),
            None if !fallback.is_empty() => fallback.to_owned(),
            None => {
                let user = jid.split('@').next().unwrap_or(jid);
                if jid.ends_with("@s.whatsapp.net") {
                    format!("+{user}")
                } else {
                    user.to_owned()
                }
            }
        }
    }
}

impl Engine {
    fn exports_dir(&self) -> PathBuf {
        self.vault
            .path()
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("exports")
    }

    pub(crate) async fn export(self: Arc<Self>, cmd: Command) {
        let done = match valid_chat(&cmd.chat) {
            None => Done::failed("invalid_chat"),
            Some(raw) => {
                let chat = self.canonical(&raw).await;
                let stale = || {
                    let _ = std::fs::remove_dir_all(self.exports_dir());
                };
                match self.exports.start(&cmd.id, &chat.to_string(), stale) {
                    None => Done::failed("export_running"),
                    Some((mut feed, mut cancel)) => {
                        let done = self.run_export(&cmd, &chat, &mut feed, &mut cancel).await;
                        self.exports.finish(&cmd.id);
                        done
                    }
                }
            }
        };
        self.emit(Frame::ExportDone {
            id: cmd.id,
            path: done.path,
            messages: done.messages,
            complete: done.complete,
            reason: done.reason.map(str::to_owned),
            missing_media: done.missing,
        });
    }

    async fn run_export(
        &self,
        cmd: &Command,
        chat: &Jid,
        feed: &mut mpsc::UnboundedReceiver<Feed>,
        cancel: &mut watch::Receiver<bool>,
    ) -> Done {
        let work = self.exports_dir().join(random_token());
        if create_private_dir(&work).is_err() {
            return Done::failed(WRITE_FAILED);
        }
        let done = self.collect_and_write(cmd, chat, &work, feed, cancel).await;
        let _ = std::fs::remove_dir_all(&work);
        done
    }

    async fn collect_and_write(
        &self,
        cmd: &Command,
        chat: &Jid,
        work: &Path,
        feed: &mut mpsc::UnboundedReceiver<Feed>,
        cancel: &mut watch::Receiver<bool>,
    ) -> Done {
        let Ok(mut spool) = Spool::create(&work.join("messages")) else {
            return Done::failed(WRITE_FAILED);
        };
        let chat_str = chat.to_string();
        for stored in self.read_state(|p| p.messages_of(&chat_str)) {
            if spool
                .apply(Item::Message(Box::new(Entry::from_stored(&stored))))
                .is_err()
            {
                return Done::failed(WRITE_FAILED);
            }
        }
        let progress = |s: &Spool| {
            self.emit(Frame::ExportProgress {
                id: cmd.id.clone(),
                messages: s.len() as i64,
                oldest_ts: s.oldest_ts(),
            });
        };
        progress(&spool);
        let outcome = if self.ready().is_some() {
            let phone = Phone {
                engine: self,
                export: &cmd.id,
                chat: self.raw_chat_for(chat),
            };
            page(
                &phone,
                &mut spool,
                feed,
                cancel,
                &Limits::default(),
                progress,
            )
            .await
        } else {
            Outcome::Incomplete(NOT_CONNECTED)
        };
        while let Ok(fed) = feed.try_recv() {
            if let Feed::Live(item) = fed
                && spool.apply(item).is_err()
            {
                return Done::failed(WRITE_FAILED);
            }
        }
        let (complete, reason) = match outcome {
            Outcome::Complete => (true, None),
            Outcome::Incomplete(reason) => (false, Some(reason)),
            Outcome::Cancelled => return Done::failed(CANCELLED),
            Outcome::Failed => return Done::failed(WRITE_FAILED),
        };
        match self.write_export(&mut spool, chat, cmd, work, cancel).await {
            Ok((path, written)) => Done {
                path: path.to_string_lossy().into_owned(),
                messages: written.lines,
                complete,
                reason,
                missing: written.missing,
            },
            Err(Stop::Cancelled) => Done::failed(CANCELLED),
            Err(Stop::Failed) => Done::failed(WRITE_FAILED),
        }
    }

    async fn my_name(&self) -> String {
        let (pn, push) = match self.client() {
            Some(client) => (client.pn(), client.push_name()),
            None => self.stored_account().await,
        };
        if !push.is_empty() {
            return push;
        }
        pn.map(|pn| format!("+{}", pn.user)).unwrap_or_default()
    }

    async fn chat_title(&self, chat: &Jid, names: &mut Names) -> String {
        let jid = chat.to_string();
        names.learn(self, &jid).await;
        names.of(&jid, "")
    }

    /// Where the file goes: inside `path` when it is a folder, else `path` itself.
    fn export_target(path: &str, title: &str, zip: bool) -> Option<PathBuf> {
        if path.is_empty() {
            return None;
        }
        let path = Path::new(path);
        if path.is_dir() {
            let ext = if zip { "zip" } else { "txt" };
            Some(path.join(format!("WhatsApp Chat with {}.{ext}", safe_name(title))))
        } else {
            Some(path.to_path_buf())
        }
    }

    async fn write_export(
        &self,
        spool: &mut Spool,
        chat: &Jid,
        cmd: &Command,
        work: &Path,
        cancel: &watch::Receiver<bool>,
    ) -> Result<(PathBuf, Written), Stop> {
        let mut names = Names::default();
        let title = self.chat_title(chat, &mut names).await;
        let target = Self::export_target(&cmd.path, &title, cmd.media).ok_or(Stop::Failed)?;
        let (partial, out) = private_sibling(&target).map_err(|_| Stop::Failed)?;
        let written = self
            .write_into(
                spool, chat, cmd.media, &title, out, work, cancel, &mut names,
            )
            .await
            .and_then(|written| {
                std::fs::rename(&partial, &target).map_err(|_| Stop::Failed)?;
                Ok(written)
            });
        if written.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        written.map(|written| (target, written))
    }

    #[allow(clippy::too_many_arguments)]
    async fn write_into(
        &self,
        spool: &mut Spool,
        chat: &Jid,
        media: bool,
        title: &str,
        out: File,
        work: &Path,
        cancel: &watch::Receiver<bool>,
        names: &mut Names,
    ) -> Result<Written, Stop> {
        let io = |_: io::Error| Stop::Failed;
        let tz = chrono::Local;
        let me = self.my_name().await;
        let chat_str = chat.to_string();
        let (mut zip, text_file) = if media {
            let text = File::create(work.join("chat.txt")).map_err(io)?;
            (Some(Zip::new(out)), text)
        } else {
            (None, out)
        };
        let mut text = BufWriter::new(text_file);
        let mut files = MediaNames::default();
        let mut missing = 0;
        let mut lines = 0;
        for key in spool.ordered() {
            if *cancel.borrow() {
                return Err(Stop::Cancelled);
            }
            let Some(e) = spool.get(&key).map_err(io)? else {
                continue;
            };
            let author = if e.sender == "me" || e.mine {
                me.clone()
            } else {
                names.learn(self, &e.sender).await;
                names.of(&e.sender, &e.author)
            };
            if names_people(e.stub) {
                for p in &e.params {
                    names.learn(self, p).await;
                }
            }
            let mut file = None;
            if let Some(zip) = zip.as_mut()
                && !e.kind.is_empty()
                && !e.deleted
            {
                let name = files.next(&e.kind, &e.mime, &e.file_name, &local_day(&tz, e.ts));
                let at = tz
                    .timestamp_millis_opt(e.ts)
                    .earliest()
                    .map(|d| DosTime::from(d.naive_local()))
                    .unwrap_or_default();
                if self.attach(&chat_str, &e, zip, &name, at, work).await? {
                    file = Some(name);
                } else {
                    files.undo(&name);
                    missing += 1;
                }
            }
            let lookup = |jid: &str| names.of(jid, "");
            if let Some(line) = render(&e, &stamp(&tz, e.ts), &author, file.as_deref(), &lookup) {
                text.write_all(line.as_bytes()).map_err(io)?;
                lines += 1;
            }
        }
        let text_file = text.into_inner().map_err(|e| io(e.into_error()))?;
        match zip {
            Some(mut zip) => {
                drop(text_file);
                let mut chat_txt = File::open(work.join("chat.txt")).map_err(io)?;
                let size = chat_txt.metadata().map_err(io)?.len();
                let at = chrono::Local
                    .timestamp_millis_opt(now())
                    .earliest()
                    .map(|d| DosTime::from(d.naive_local()))
                    .unwrap_or_default();
                zip.add(
                    &format!("WhatsApp Chat with {}.txt", safe_name(title)),
                    &mut chat_txt,
                    size,
                    true,
                    at,
                )
                .map_err(io)?;
                zip.finish().map_err(io)?;
            }
            None => text_file.sync_all().map_err(io)?,
        }
        Ok(Written { missing, lines })
    }

    /// Puts one attachment in the archive: the copy already downloaded, else
    /// a fresh download; false when WhatsApp no longer has it.
    async fn attach(
        &self,
        chat: &str,
        e: &Entry,
        zip: &mut Zip,
        name: &str,
        at: DosTime,
        work: &Path,
    ) -> Result<bool, Stop> {
        if e.media.is_empty() || e.size > MAX_DOWNLOAD {
            return Ok(false);
        }
        let cached = self.media_dir().join(media_file(
            &format!("{chat}:{}", e.key),
            &e.kind,
            &e.mime,
            &e.file_name,
        ));
        let source = if std::fs::metadata(&cached).is_ok_and(|m| m.len() > 0) {
            cached
        } else {
            let part = work.join("download");
            let Ok(file) = File::create(&part) else {
                return Err(Stop::Failed);
            };
            match self.download_into(&e.kind, &e.media, file).await {
                Some(file) if file.sync_all().is_ok() => part,
                _ => return Ok(false),
            }
        };
        let Ok(mut file) = File::open(&source) else {
            return Ok(false);
        };
        let size = file.metadata().map(|m| m.len()).unwrap_or_default();
        zip.add(name, &mut file, size, false, at)
            .map_err(|_| Stop::Failed)?;
        Ok(true)
    }

    /// An on-demand answer as the export takes it.
    pub(crate) async fn export_batch(
        &self,
        chat: &Jid,
        conversation: &wa::Conversation,
        me: &Jid,
        session: Option<String>,
    ) -> Batch {
        use wa::conversation::EndOfHistoryTransferType as T;
        let mut items = Vec::new();
        let mut oldest: Option<Anchor> = None;
        let ephemeral = conversation.ephemeral_expiration.unwrap_or(0) != 0;
        for entry in &conversation.messages {
            let Some(web) = entry.message.as_option() else {
                continue;
            };
            let Some(key) = web.key.as_option() else {
                continue;
            };
            let (Some(id), Some(secs)) = (key.id.clone(), web.message_timestamp) else {
                continue;
            };
            let anchor = Anchor {
                key: id,
                mine: key.from_me.unwrap_or(false),
                ts: (secs as i64).saturating_mul(1000),
            };
            if oldest.as_ref().is_none_or(|o| anchor.older_than(o)) {
                oldest = Some(anchor);
            }
            if ephemeral {
                continue;
            }
            if let Some(item) = self.history_item(chat, web, me).await {
                items.push(item);
            }
        }
        let end = match conversation.end_of_history_transfer_type {
            None => End::Unsaid,
            Some(T::COMPLETE_AND_NO_MORE_MESSAGE_REMAIN_ON_PRIMARY) => End::NoMore,
            Some(T::COMPLETE_ON_DEMAND_SYNC_WITH_MORE_MSG_ON_PRIMARY_BUT_NO_ACCESS) => {
                End::NoAccess
            }
            Some(_) => End::More,
        };
        Batch {
            session,
            items,
            oldest,
            end,
        }
    }

    async fn history_item(&self, chat: &Jid, web: &wa::WebMessageInfo, me: &Jid) -> Option<Item> {
        if let Some((message, info)) = parse_web(chat, web, me) {
            return self.item_of(&message, &info).await;
        }
        let stub = web.message_stub_type? as i32;
        let key = web.key.as_option()?;
        let mine = key.from_me.unwrap_or(false);
        let sender = if mine {
            "me".to_owned()
        } else {
            let from = web
                .participant
                .as_deref()
                .filter(|p| !p.is_empty())
                .or(key.participant.as_deref().filter(|p| !p.is_empty()));
            match from.and_then(|f| f.parse::<Jid>().ok()) {
                Some(jid) => self.canonical(&jid).await.to_string(),
                None if chat.server.as_str() != "g.us" => self.canonical(chat).await.to_string(),
                None => String::new(),
            }
        };
        let mut params = Vec::new();
        for p in &web.message_stub_parameters {
            params.push(match p.parse::<Jid>() {
                Ok(jid) if names_people(stub) && (jid.is_pn() || jid.is_lid()) => {
                    self.canonical(&jid).await.to_string()
                }
                _ => p.clone(),
            });
        }
        let revoked = stub == wa::web_message_info::StubType::REVOKE as i32;
        Some(Item::Message(Box::new(Entry {
            key: key.id.clone()?,
            ts: (web.message_timestamp? as i64).saturating_mul(1000),
            mine,
            sender,
            author: web.push_name.clone().unwrap_or_default(),
            deleted: revoked,
            stub: if revoked { 0 } else { stub },
            params,
            ..Entry::default()
        })))
    }

    /// A live or history message as the export takes it, filtered as the cache is.
    pub(crate) async fn item_of(&self, message: &wa::Message, info: &MessageInfo) -> Option<Item> {
        if message.is_ephemeral() || message.is_view_once() {
            return None;
        }
        let base = message.get_base_message();
        if context_of(base).and_then(|c| c.expiration).unwrap_or(0) != 0
            || base.reaction_message.as_option().is_some()
        {
            return None;
        }
        if let Some(p) = base.protocol_message.as_option() {
            let by = self
                .sender_key(info.source.is_from_me, &info.source.sender)
                .await;
            let ts = info.timestamp.timestamp_millis();
            return change_of(p, &by, info.source.is_group, ts).map(Item::Change);
        }
        let stored = self.stored_of(base, info).await?;
        Some(Item::Message(Box::new(Entry::from_stored(&stored))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, ts: i64, sender: &str, text: &str) -> Entry {
        Entry {
            key: key.into(),
            ts,
            mine: sender == "me",
            sender: sender.into(),
            text: text.into(),
            ..Entry::default()
        }
    }

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rv-export-test-{}", random_token()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const ALICE: &str = "33600000001@s.whatsapp.net";
    const BOB: &str = "33600000002@s.whatsapp.net";

    #[test]
    fn the_golden_export() {
        let tz = chrono::FixedOffset::east_opt(3600).unwrap();
        let at = |h: u32, m: u32| {
            tz.with_ymd_and_hms(2026, 12, 5, h, m, 0)
                .unwrap()
                .timestamp_millis()
        };
        let names = |jid: &str| match jid {
            ALICE => "Alice Martin".to_owned(),
            BOB => "Bob".to_owned(),
            _ => String::new(),
        };
        let mut files = MediaNames::default();
        let photo = Entry {
            kind: "image".into(),
            mime: "image/jpeg".into(),
            text: "caption of the picture".into(),
            ..entry("3", at(14, 5), ALICE, "")
        };
        let photo_name = files.next(&photo.kind, &photo.mime, "", &local_day(&tz, photo.ts));
        let video = Entry {
            kind: "video".into(),
            mime: "video/mp4".into(),
            ..entry("4", at(14, 6), BOB, "")
        };
        let rows: Vec<(Entry, &str, Option<String>)> = vec![
            (entry("1", at(14, 3), ALICE, "Hello"), "Alice Martin", None),
            (
                entry(
                    "2",
                    at(14, 4),
                    BOB,
                    "first line\r\nsecond line of the same message",
                ),
                "Bob",
                None,
            ),
            (photo, "Alice Martin", Some(photo_name)),
            (video, "Bob", None),
            (
                Entry {
                    deleted: true,
                    ..entry("5", at(14, 7), ALICE, "")
                },
                "Alice Martin",
                None,
            ),
            (
                Entry {
                    stub: 20,
                    params: vec!["Team".into()],
                    ..entry("6", at(14, 8), BOB, "")
                },
                "Bob",
                None,
            ),
            (
                Entry {
                    stub: 27,
                    params: vec![ALICE.into()],
                    ..entry("7", at(14, 9), BOB, "")
                },
                "Bob",
                None,
            ),
            (
                Entry {
                    stub: 2,
                    ..entry("8", at(14, 10), BOB, "")
                },
                "Bob",
                None,
            ),
            (entry("9", at(14, 11), "me", "mine"), "Me Myself", None),
        ];
        let text: String = rows
            .iter()
            .filter_map(|(e, author, file)| {
                render(e, &stamp(&tz, e.ts), author, file.as_deref(), &names)
            })
            .collect();
        assert_eq!(
            text,
            "05/12/2026, 14:03 - Alice Martin: Hello\n\
             05/12/2026, 14:04 - Bob: first line\n\
             second line of the same message\n\
             05/12/2026, 14:05 - Alice Martin: IMG-20261205-WA0001.jpg (file attached)\n\
             caption of the picture\n\
             05/12/2026, 14:06 - Bob: <Media omitted>\n\
             05/12/2026, 14:07 - Alice Martin: This message was deleted\n\
             05/12/2026, 14:08 - Bob created the group \"Team\"\n\
             05/12/2026, 14:09 - Bob added Alice Martin\n\
             05/12/2026, 14:11 - Me Myself: mine\n"
        );
    }

    #[test]
    fn media_names_count_in_order_and_never_repeat() {
        let mut files = MediaNames::default();
        assert_eq!(
            files.next("image", "image/jpeg", "", "20261205"),
            "IMG-20261205-WA0001.jpg"
        );
        assert_eq!(
            files.next("voice", "audio/ogg; codecs=opus", "", "20261205"),
            "PTT-20261205-WA0002.ogg"
        );
        assert_eq!(
            files.next("document", "application/pdf", "report.pdf", "20261205"),
            "report.pdf",
            "a document keeps its own name"
        );
        assert_eq!(
            files.next("document", "application/pdf", "report.pdf", "20261206"),
            "report (2).pdf"
        );
        assert_eq!(
            files.next("document", "application/pdf", "", "20261206"),
            "DOC-20261206-WA0003.pdf"
        );
        assert_eq!(
            files.next("gif", "video/mp4", "", "20261206"),
            "VID-20261206-WA0004.mp4"
        );
        assert_eq!(
            files.next("sticker", "image/webp", "", "20261206"),
            "STK-20261206-WA0005.webp"
        );
        assert_eq!(
            files.next("audio", "audio/mpeg", "", "20261206"),
            "AUD-20261206-WA0006.mp3"
        );
        assert_eq!(
            files.next("document", "", "a/b:c.txt", "20261206"),
            "a_b_c.txt"
        );
        let gone = files.next("image", "image/jpeg", "", "20261207");
        files.undo(&gone);
        assert_eq!(
            files.next("image", "image/jpeg", "", "20261207"),
            "IMG-20261207-WA0007.jpg",
            "a media that could not be had leaves no gap"
        );
    }

    #[test]
    fn names_safe_on_every_file_system() {
        assert_eq!(safe_name("Team: \"A/B\"?"), "Team_ _A_B__");
        assert_eq!(safe_name(" ..hidden. "), "hidden");
        assert_eq!(safe_name("..."), "chat");
        assert_eq!(safe_name(&"é".repeat(300)).chars().count(), 120);
    }

    #[test]
    fn a_message_seen_twice_is_kept_once() {
        let dir = scratch();
        let mut spool = Spool::create(&dir.join("spool")).unwrap();
        let first = entry("A", 1_000, ALICE, "hello");
        spool.apply(Item::Message(Box::new(first.clone()))).unwrap();
        spool
            .apply(Item::Message(Box::new(entry(
                "A",
                1_000,
                ALICE,
                "other copy",
            ))))
            .unwrap();
        spool
            .apply(Item::Message(Box::new(entry("B", 500, BOB, "older"))))
            .unwrap();
        assert_eq!(spool.len(), 2);
        assert_eq!(spool.get("A").unwrap().unwrap(), first);
        assert_eq!(spool.ordered(), vec!["B".to_owned(), "A".to_owned()]);
        assert_eq!(spool.oldest_ts(), 500);
        spool
            .apply(Item::Message(Box::new(Entry {
                deleted: true,
                ..entry("A", 1_000, ALICE, "")
            })))
            .unwrap();
        let a = spool.get("A").unwrap().unwrap();
        assert!(a.deleted && a.text.is_empty(), "a revoked copy wins");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn edits_and_deletions_find_their_message_whichever_comes_first() {
        let dir = scratch();
        let mut spool = Spool::create(&dir.join("spool")).unwrap();
        let edit = |key: &str, text: &str, by: &str, ts: i64| {
            Item::Change(Change::Edit {
                key: key.into(),
                text: text.into(),
                by: by.into(),
                ts,
            })
        };
        spool.apply(edit("A", "second", ALICE, 30)).unwrap();
        spool.apply(edit("A", "first", ALICE, 20)).unwrap();
        spool.apply(edit("B", "not theirs", BOB, 20)).unwrap();
        spool
            .apply(Item::Change(Change::Delete {
                key: "C".into(),
                by: BOB.into(),
                group: false,
            }))
            .unwrap();
        for key in ["A", "B", "C"] {
            spool
                .apply(Item::Message(Box::new(entry(key, 10, ALICE, "original"))))
                .unwrap();
        }
        assert_eq!(spool.get("A").unwrap().unwrap().text, "second");
        assert_eq!(spool.get("B").unwrap().unwrap().text, "original");
        assert!(
            !spool.get("C").unwrap().unwrap().deleted,
            "only its author deletes it"
        );
        spool.apply(edit("A", "stale", ALICE, 25)).unwrap();
        assert_eq!(spool.get("A").unwrap().unwrap().text, "second");
        spool
            .apply(Item::Change(Change::Delete {
                key: "C".into(),
                by: BOB.into(),
                group: true,
            }))
            .unwrap();
        assert!(
            spool.get("C").unwrap().unwrap().deleted,
            "a group admin may"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A phone that answers from a fixed history, `PAGE` messages at a time.
    struct FakePhone {
        history: Vec<Entry>,
        page: usize,
        silent_from: Option<usize>,
        no_more: bool,
        feed: mpsc::UnboundedSender<Feed>,
        asked: Mutex<Vec<Option<Anchor>>>,
        failures: Mutex<u32>,
    }

    impl History for FakePhone {
        fn allowed(&self) -> bool {
            true
        }

        fn failed(&self) {
            *self.failures.lock().unwrap() += 1;
        }

        fn answered(&self) {}

        async fn ask(&self, anchor: Option<&Anchor>) -> Option<String> {
            let mut asked = self.asked.lock().unwrap();
            asked.push(anchor.cloned());
            let n = asked.len();
            let id = format!("req{n}");
            if self.silent_from.is_some_and(|s| n >= s) {
                return Some(id);
            }
            let before = anchor.map_or(i64::MAX, |a| a.ts);
            let mut older: Vec<&Entry> = self.history.iter().filter(|e| e.ts < before).collect();
            older.sort_by_key(|e| std::cmp::Reverse(e.ts));
            older.truncate(self.page);
            let last = older.len() < self.page;
            let items = older
                .iter()
                .map(|e| Item::Message(Box::new((*e).clone())))
                .collect();
            let oldest = older.last().map(|e| e.anchor());
            let end = if last && self.no_more {
                End::NoMore
            } else {
                End::Unsaid
            };
            let _ = self.feed.send(Feed::Batch(Batch {
                session: Some(id.clone()),
                items,
                oldest,
                end,
            }));
            Some(id)
        }
    }

    fn phone(history: Vec<Entry>, feed: mpsc::UnboundedSender<Feed>) -> FakePhone {
        FakePhone {
            history,
            page: 50,
            silent_from: None,
            no_more: false,
            feed,
            asked: Mutex::new(Vec::new()),
            failures: Mutex::new(0),
        }
    }

    fn quick() -> Limits {
        Limits {
            wait: Duration::from_millis(50),
            tries: 2,
        }
    }

    fn long_chat(n: i64) -> Vec<Entry> {
        (1..=n)
            .map(|i| {
                entry(
                    &format!("M{i:06}"),
                    i * 1000,
                    if i % 3 == 0 { "me" } else { ALICE },
                    "x",
                )
            })
            .collect()
    }

    #[tokio::test]
    async fn the_whole_history_past_the_cache() {
        let dir = scratch();
        let mut spool = Spool::create(&dir.join("spool")).unwrap();
        let history = long_chat(1234);
        for e in &history[1200..] {
            spool.apply(Item::Message(Box::new(e.clone()))).unwrap();
        }
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_cancel_tx, mut cancel) = watch::channel(false);
        let fake = phone(history, tx);
        let mut pages = 0;
        let outcome = page(&fake, &mut spool, &mut rx, &mut cancel, &quick(), |_| {
            pages += 1
        })
        .await;
        assert_eq!(outcome, Outcome::Complete);
        assert_eq!(spool.len(), 1234);
        assert_eq!(spool.oldest_ts(), 1000);
        let asked = fake.asked.lock().unwrap();
        assert_eq!(
            asked[0],
            Some(Anchor {
                key: "M001201".into(),
                mine: false,
                ts: 1_201_000
            }),
            "the first request starts from the oldest message held"
        );
        assert_eq!(asked.len(), 25, "24 full pages, then an empty one");
        assert_eq!(pages, 24);
        assert_eq!(*fake.failures.lock().unwrap(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn the_phone_saying_no_more_ends_it_at_once() {
        let dir = scratch();
        let mut spool = Spool::create(&dir.join("spool")).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_cancel_tx, mut cancel) = watch::channel(false);
        let fake = FakePhone {
            no_more: true,
            ..phone(long_chat(120), tx)
        };
        let outcome = page(&fake, &mut spool, &mut rx, &mut cancel, &quick(), |_| {}).await;
        assert_eq!(outcome, Outcome::Complete);
        assert_eq!(spool.len(), 120);
        assert_eq!(fake.asked.lock().unwrap().len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn a_silent_phone_leaves_it_incomplete() {
        let dir = scratch();
        let mut spool = Spool::create(&dir.join("spool")).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_cancel_tx, mut cancel) = watch::channel(false);
        let fake = FakePhone {
            silent_from: Some(2),
            ..phone(long_chat(500), tx)
        };
        let outcome = page(&fake, &mut spool, &mut rx, &mut cancel, &quick(), |_| {}).await;
        assert_eq!(outcome, Outcome::Incomplete(PHONE_UNREACHABLE));
        assert_eq!(spool.len(), 50, "the page that came is kept");
        assert_eq!(*fake.failures.lock().unwrap(), 2);
        let asked = fake.asked.lock().unwrap();
        assert_eq!(
            asked[1], asked[2],
            "an unanswered request is asked again from the same message"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn a_cancel_stops_the_wait() {
        let dir = scratch();
        let mut spool = Spool::create(&dir.join("spool")).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (cancel_tx, mut cancel) = watch::channel(false);
        let fake = FakePhone {
            silent_from: Some(1),
            ..phone(long_chat(10), tx)
        };
        let limits = Limits {
            wait: Duration::from_secs(60),
            tries: 3,
        };
        let stop = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            cancel_tx.send_replace(true);
            std::future::pending::<()>().await
        };
        let outcome = tokio::select! {
            o = page(&fake, &mut spool, &mut rx, &mut cancel, &limits, |_| {}) => o,
            _ = stop => unreachable!(),
        };
        assert_eq!(outcome, Outcome::Cancelled);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn live_messages_and_stray_answers_land_too() {
        let dir = scratch();
        let mut spool = Spool::create(&dir.join("spool")).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_cancel_tx, mut cancel) = watch::channel(false);
        tx.send(Feed::Live(Item::Message(Box::new(entry(
            "NEW", 999_000, BOB, "live",
        )))))
        .unwrap();
        tx.send(Feed::Batch(Batch {
            session: Some("someone else's".into()),
            items: vec![Item::Message(Box::new(entry(
                "M000030", 30_000, ALICE, "x",
            )))],
            oldest: None,
            end: End::NoMore,
        }))
        .unwrap();
        let fake = phone(long_chat(60), tx);
        let outcome = page(&fake, &mut spool, &mut rx, &mut cancel, &quick(), |_| {}).await;
        assert_eq!(outcome, Outcome::Complete);
        assert_eq!(spool.len(), 61);
        assert_eq!(spool.get("NEW").unwrap().unwrap().text, "live");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn more_left_that_never_comes_is_not_complete() {
        let dir = scratch();
        let mut spool = Spool::create(&dir.join("spool")).unwrap();
        spool
            .apply(Item::Message(Box::new(entry("A", 5000, ALICE, "x"))))
            .unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_cancel_tx, mut cancel) = watch::channel(false);
        tx.send(Feed::Batch(Batch {
            session: None,
            items: vec![],
            oldest: None,
            end: End::More,
        }))
        .unwrap();
        let fake = FakePhone {
            silent_from: Some(1),
            ..phone(vec![], mpsc::unbounded_channel().0)
        };
        let outcome = page(&fake, &mut spool, &mut rx, &mut cancel, &quick(), |_| {}).await;
        assert_eq!(outcome, Outcome::Incomplete(HISTORY_UNAVAILABLE));
        let _ = std::fs::remove_dir_all(dir);
    }

    struct Frames(Mutex<Vec<serde_json::Value>>);

    impl crate::engine::Sink for Frames {
        fn frame(&self, frame: String) {
            self.0
                .lock()
                .unwrap()
                .push(serde_json::from_str(&frame).unwrap());
        }
    }

    #[test]
    fn an_engine_offline_writes_what_it_holds_and_says_it_is_partial() {
        let dir = scratch();
        let frames = Arc::new(Frames(Mutex::new(Vec::new())));
        let mut device =
            crate::engine::Device::open(&dir.join("state"), &[7; 32], frames.clone()).unwrap();
        let (engine, runtime) = device.live().unwrap();
        let stored = |key: &str, ts: i64, sender: &str, text: &str| Stored {
            message: wire::Message {
                id: format!("{ALICE}:{key}"),
                chat: ALICE.into(),
                sender: sender.into(),
                mine: sender == "me",
                author: "alice push".into(),
                text: text.into(),
                ts,
                ..wire::Message::default()
            },
            ..Stored::default()
        };
        engine.with_state(|p| {
            p.update_contact(ALICE, |c| c.full_name = "Alice Martin".into());
            p.remember(stored("B", 2_000_000, ALICE, "two\nlines"));
            p.remember(stored("A", 1_000_000, ALICE, "Hello"));
            let mut photo = stored("C", 3_000_000, ALICE, "a caption");
            photo.message.kind = "image".into();
            photo.message.mime = "image/jpeg".into();
            p.remember(photo);
            let mut gone = stored("D", 4_000_000, ALICE, "");
            gone.message.deleted = true;
            p.remember(gone);
            let mut elsewhere = stored("X", 5_000_000, BOB, "elsewhere");
            elsewhere.message.id = format!("{BOB}:X");
            elsewhere.message.chat = BOB.into();
            p.remember(elsewhere);
        });
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let export = |id: &str, media: bool| {
            let cmd = Command {
                kind: "export".into(),
                id: id.into(),
                chat: ALICE.into(),
                path: out.to_string_lossy().into_owned(),
                media,
                ..Command::default()
            };
            let engine = Arc::clone(engine);
            runtime.block_on(async move { engine.export(cmd).await });
        };
        export("t", false);
        export("z", true);
        let done: Vec<serde_json::Value> = frames
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|f| f["type"] == "export_done")
            .cloned()
            .collect();
        let text_path = out.join("WhatsApp Chat with Alice Martin.txt");
        let zip_path = out.join("WhatsApp Chat with Alice Martin.zip");
        assert_eq!(
            done,
            vec![
                serde_json::json!({"type": "export_done", "id": "t", "path": text_path.to_string_lossy(),
                    "messages": 4, "complete": false, "reason": "not_connected", "missing_media": 0}),
                serde_json::json!({"type": "export_done", "id": "z", "path": zip_path.to_string_lossy(),
                    "messages": 4, "complete": false, "reason": "not_connected", "missing_media": 1}),
            ]
        );
        let tz = chrono::Local;
        assert_eq!(
            std::fs::read_to_string(&text_path).unwrap(),
            format!(
                "{} - Alice Martin: Hello\n{} - Alice Martin: two\nlines\n{} - Alice Martin: <Media omitted>\na caption\n{} - Alice Martin: This message was deleted\n",
                stamp(&tz, 1_000_000),
                stamp(&tz, 2_000_000),
                stamp(&tz, 3_000_000),
                stamp(&tz, 4_000_000)
            )
        );
        assert!(std::fs::read(&zip_path).unwrap().starts_with(b"PK\x03\x04"));
        assert_eq!(
            std::fs::read_dir(dir.join("exports")).unwrap().count(),
            0,
            "the spool goes with the export"
        );
        device.close();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_request_budget_recovers_after_the_cooldown() {
        let exports = Exports::default();
        for i in 0..FAILURE_LIMIT {
            assert!(exports.allowed(i));
            exports.failed(i);
        }
        assert!(!exports.allowed(FAILURE_LIMIT));
        assert!(exports.allowed(COOLDOWN_MS + FAILURE_LIMIT));
    }

    #[test]
    fn whatsapp_webs_own_figures() {
        assert_eq!(
            (PAGE, WAIT_MS, FAILURE_LIMIT, COOLDOWN_MS),
            (50, 10_000, 10, 7_200_000)
        );
    }
}
