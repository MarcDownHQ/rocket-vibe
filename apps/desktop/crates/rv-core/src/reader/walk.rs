//! A walk back through one room or all of them, resumed call after call from
//! an opaque cursor. A room is read newest first, one server page or one thread
//! at a time; whatever could not be read is a gap, never an absence.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::time::{Instant, timeout_at};

use super::source::{Chunk, Span};
use super::{FRESH, Fault, Kept, ReadError, ReadRoom, Reader};
use crate::store::MessageRow;

const VERSION: u8 = 1;
/// A walk stuck at one place this many calls in a row gives that place up.
const STALLS: u8 = 3;

#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Every readable room when None.
    pub room: Option<String>,
    /// Milliseconds since the epoch, both included.
    pub since: Option<i64>,
    pub until: Option<i64>,
    /// Only what I wrote.
    pub mine: bool,
    /// My messages the server has not taken yet too, on the first page.
    pub unsent: bool,
    pub limit: usize,
    pub cursor: Option<String>,
}

/// No request starts after `soft`, none is waited for after `hard`.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    pub soft: Duration,
    pub hard: Duration,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub row: MessageRow,
    pub room: String,
}

/// A stretch of time not fully read, in one room or, without one, in them all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    /// Id and name.
    pub room: Option<(String, String)>,
    pub since: Option<i64>,
    pub until: i64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// Room by room, oldest first inside each.
    pub messages: Vec<Found>,
    /// Where the walk goes on; None once it is over.
    pub next: Option<String>,
    pub gaps: Vec<Gap>,
    /// The walk is over and left no gap, on this page or an earlier one.
    pub complete: bool,
    /// The server asked to wait, this many seconds when it said so.
    pub paused: Option<Option<u64>>,
    pub until: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Position {
    /// Empty before the first room.
    room: String,
    /// Past the rooms: the followed threads older than the range.
    followed: bool,
    page: Option<String>,
    thread: Option<(String, String)>,
    /// The room's messages newer than this were all read.
    reached: Option<i64>,
    /// The rest of the room comes from this computer's copy.
    local: bool,
    /// The last message given of the page or thread.
    after: Option<(i64, String)>,
}

#[derive(Serialize, Deserialize)]
struct Cursor {
    v: u8,
    query: String,
    until: i64,
    gaps: bool,
    stalls: u8,
    at: Position,
}

impl Cursor {
    fn write(&self) -> String {
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).expect("cursor"))
    }

    fn read(text: &str, query: &str) -> Result<Self, ReadError> {
        URL_SAFE_NO_PAD
            .decode(text)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|cursor| cursor.v == VERSION && cursor.query == query)
            .ok_or(ReadError::Cursor)
    }
}

/// What a cursor belongs to: the account and every argument but the page size.
fn fingerprint(reader: &Reader, query: &Query) -> String {
    let info = &reader.info;
    let of = (&info.base_url, &info.user_id, &query.room, query.since, query.until, query.mine, query.unsent);
    let digest = Sha256::digest(serde_json::to_vec(&of).expect("query"));
    digest[..12].iter().map(|b| format!("{b:02x}")).collect()
}

struct Walk<'a> {
    query: &'a Query,
    span: Span,
    me: String,
    rooms: Vec<ReadRoom>,
    found: Vec<Found>,
    held: HashMap<String, usize>,
    gaps: Vec<Gap>,
    /// The server cannot be asked any more in this call.
    offline: bool,
    threads_apart: bool,
}

impl Walk<'_> {
    fn gap(&mut self, room: Option<&ReadRoom>, until: Option<i64>, reason: String) {
        let room = room.map(|r| (r.row.rid.clone(), r.row.name.clone()));
        let gap = Gap { room, since: self.span.since, until: until.unwrap_or(self.span.until), reason };
        if !self.gaps.contains(&gap) {
            self.gaps.push(gap);
        }
    }

    fn room(&self, rid: &str) -> Option<ReadRoom> {
        self.rooms.iter().find(|r| r.row.rid == rid).cloned()
    }

    /// The first room after `rid` that may hold something, those that cannot
    /// be read said on the way.
    fn room_after(&mut self, rid: &str) -> Option<Position> {
        let rest: Vec<ReadRoom> = self.rooms.iter().filter(|r| r.row.rid.as_str() > rid).cloned().collect();
        for room in rest {
            let settled = !self.offline && room.quiet.zip(self.span.since).is_some_and(|(quiet, since)| quiet < since);
            if settled {
                continue;
            }
            if !room.row.encrypted {
                return Some(Position { room: room.row.rid, ..Default::default() });
            }
            self.gap(Some(&room), None, "encrypted room; open it in RocketVibe".into());
        }
        None
    }

    /// The thread after `current` among a page's, in an order a page read again keeps.
    fn thread_after(&self, page: &Chunk, current: Option<&(String, String)>) -> Option<(String, String)> {
        let readable = |t: &&(String, String)| self.room(&t.0).is_some_and(|r| !r.row.encrypted);
        page.threads.iter().filter(|t| current.is_none_or(|current| *t > current)).filter(readable).min().cloned()
    }

    fn wants(&self, row: &MessageRow) -> bool {
        !self.query.mine || (row.author_id == self.me && row.system_type.is_none())
    }

    fn push(&mut self, row: MessageRow, room: &ReadRoom) {
        match self.held.get(&row.id) {
            Some(&index) if self.found[index].row.outbox_status.is_some() => self.found[index].row = row,
            Some(_) => {}
            None => {
                self.held.insert(row.id.clone(), self.found.len());
                self.found.push(Found { row, room: room.row.name.clone() });
            }
        }
    }

    /// Gives a unit's messages after the last one given; false once the answer is full.
    fn give(&mut self, rows: &[MessageRow], room: &ReadRoom, after: &mut Option<(i64, String)>) -> bool {
        let mut rows: Vec<&MessageRow> =
            rows.iter().filter(|row| after.as_ref().is_none_or(|(ts, id)| (row.ts, &row.id) < (*ts, id))).collect();
        rows.sort_by(|a, b| (b.ts, &b.id).cmp(&(a.ts, &a.id)));
        for row in rows {
            if !self.wants(row) {
                continue;
            }
            if self.found.len() >= self.query.limit {
                return false;
            }
            self.push(row.clone(), room);
            *after = Some((row.ts, row.id.clone()));
        }
        true
    }

    fn answer(mut self, next: Option<Cursor>, earlier: bool, paused: Option<Option<u64>>) -> Answer {
        let mut ranks: HashMap<String, usize> = HashMap::new();
        for found in &self.found {
            let rank = ranks.len();
            ranks.entry(found.row.rid.clone()).or_insert(rank);
        }
        self.found
            .sort_by(|a, b| (ranks[&a.row.rid], a.row.ts, &a.row.id).cmp(&(ranks[&b.row.rid], b.row.ts, &b.row.id)));
        Answer {
            complete: next.is_none() && !earlier && self.gaps.is_empty(),
            messages: self.found,
            next: next.map(|cursor| cursor.write()),
            gaps: self.gaps,
            paused,
            until: self.span.until,
        }
    }
}

pub(super) async fn read(reader: &mut Reader, query: &Query, budget: Budget) -> Result<Answer, ReadError> {
    let (soft, hard) = (Instant::now() + budget.soft, Instant::now() + budget.hard);
    let print = fingerprint(reader, query);
    let resumed = query.cursor.as_deref().map(|text| Cursor::read(text, &print)).transpose()?;
    let slow = |_| ReadError::Fault(Fault::Paused(None));
    timeout_at(hard, reader.refresh(resumed.is_none())).await.map_err(slow)?.map_err(ReadError::Fault)?;
    if let Some(rid) = &query.room {
        timeout_at(hard, reader.find(rid)).await.map_err(slow)??;
    }
    let first = resumed.is_none();
    let (until, earlier, mut stalls, mut at) = match resumed {
        Some(cursor) => (cursor.until, cursor.gaps, cursor.stalls, cursor.at),
        None => {
            let newest = reader.rooms.iter().map(|r| r.row.last_ts.max(r.quiet.unwrap_or(0))).max().unwrap_or(0);
            let now = newest.max(chrono::Utc::now().timestamp_millis());
            (query.until.unwrap_or(now).min(now), false, 0, Position::default())
        }
    };
    let span = Span { since: query.since, until };
    let of_query = |r: &&ReadRoom| query.room.as_ref().is_none_or(|rid| *rid == r.row.rid);
    let mut walk = Walk {
        query,
        span,
        me: reader.source.me(&reader.info).to_owned(),
        rooms: reader.rooms.iter().filter(of_query).cloned().collect(),
        found: Vec::new(),
        held: HashMap::new(),
        gaps: Vec::new(),
        offline: reader.stale.is_some(),
        threads_apart: reader.source.threads_apart(),
    };
    if query.since.is_some_and(|since| since > until) {
        return Ok(walk.answer(None, earlier, None));
    }
    if first {
        walk.gaps = reader.source.limits(span, query.room.as_deref());
    }
    if let Some(fault) = &reader.stale {
        walk.gap(None, None, on_this_computer(fault));
    }
    if first && let Some(room) = query.room.as_deref().filter(|_| query.unsent).and_then(|rid| walk.room(rid)) {
        match reader.source.unsent(&room.row.rid) {
            Ok(rows) => {
                let within = |row: &MessageRow| row.ts <= until && query.since.is_none_or(|since| row.ts >= since);
                let rows: Vec<_> = rows.into_iter().filter(within).collect();
                walk.give(&rows, &room, &mut None);
            }
            Err(fault) => walk.gap(Some(&room), None, format!("messages waiting to be sent are missing: {fault}")),
        }
    }

    let start = at.clone();
    let resume = |at: Position, stalls: u8, walk: &Walk<'_>| Cursor {
        v: VERSION,
        query: print.clone(),
        until,
        gaps: earlier || !walk.gaps.is_empty(),
        stalls,
        at,
    };
    loop {
        let room = if at.followed { None } else { walk.room(&at.room) };
        if !at.followed && room.as_ref().is_none_or(|r| r.row.encrypted) {
            if !at.room.is_empty() {
                walk.gap(room.as_ref(), at.reached, format!("room {} can no longer be read", at.room));
            }
            match after_room(&mut walk, &at.room) {
                Some(next) => at = next,
                None => return Ok(walk.answer(None, earlier, None)),
            }
        }
        let room = if at.followed { None } else { walk.room(&at.room) };
        if walk.offline && !at.local {
            if at.followed {
                return Ok(walk.answer(None, earlier, None));
            }
            at = Position { room: at.room, reached: at.reached, local: true, ..Default::default() };
        }

        let loaded = match &room {
            Some(room) if at.local => {
                let rest = Span { since: span.since, until: at.reached.unwrap_or(until).min(until) };
                reader.source.local(&room.row.rid, rest).map(|rows| Arc::new(Chunk { rows, ..Default::default() }))
            }
            _ => timeout_at(hard, reader.page(&print, &at, room.as_ref(), span))
                .await
                .unwrap_or(Err(Fault::Paused(None))),
        };
        let loaded = match loaded {
            Ok(page) => match at.thread.clone() {
                None => Ok((page.clone(), page)),
                Some(thread) => {
                    let read = reader.thread(&print, &thread, span);
                    let read = timeout_at(hard, read).await.unwrap_or(Err(Fault::Paused(None)));
                    match read {
                        Ok(chunk) => Ok((page, chunk)),
                        Err(fault) if matches!(fault, Fault::Paused(_)) && !gives_up(stalls, &at, &start) => Err(fault),
                        Err(fault) => {
                            let of = walk.room(&thread.0);
                            let reason = format!("replies of a thread are missing: {fault}");
                            walk.gap(of.as_ref(), None, reason);
                            stalls = 0;
                            Ok((page, Arc::default()))
                        }
                    }
                }
            },
            Err(fault) => Err(fault),
        };
        let (page, unit) = match loaded {
            Ok(loaded) => loaded,
            Err(Fault::Paused(wait)) if !gives_up(stalls, &at, &start) => {
                let stalls = if at == start && walk.found.is_empty() { stalls + 1 } else { 1 };
                let next = resume(at, stalls, &walk);
                return Ok(walk.answer(Some(next), earlier, Some(wait)));
            }
            Err(fault) => {
                stalls = 0;
                let Some(room) = &room else {
                    walk.gap(None, None, format!("replies to older threads are missing: {fault}"));
                    return Ok(walk.answer(None, earlier, None));
                };
                match fault {
                    _ if at.local => walk.gap(Some(room), at.reached, fault.to_string()),
                    Fault::Refused(_) => walk.gap(Some(room), at.reached, fault.to_string()),
                    Fault::SignedOut | Fault::Offline => {
                        walk.offline = true;
                        walk.gap(None, None, on_this_computer(&fault));
                        continue;
                    }
                    _ => {
                        walk.gap(Some(room), at.reached, on_this_computer(&fault));
                        at = Position { room: at.room, reached: at.reached, local: true, ..Default::default() };
                        continue;
                    }
                }
                match after_room(&mut walk, &at.room) {
                    Some(next) => at = next,
                    None => return Ok(walk.answer(None, earlier, None)),
                }
                continue;
            }
        };

        let of = at.thread.as_ref().map(|(rid, _)| rid.clone()).unwrap_or_else(|| at.room.clone());
        if let Some(of) = walk.room(&of).filter(|r| !r.row.encrypted) {
            if unit.withheld && at.after.is_none() {
                walk.gap(Some(&of), None, "the server holds back messages of this range".into());
            }
            if !walk.give(&unit.rows, &of, &mut at.after) {
                let next = resume(at, 0, &walk);
                return Ok(walk.answer(Some(next), earlier, None));
            }
        }

        let next = if let Some(thread) = walk.thread_after(&page, at.thread.as_ref()) {
            Some(Position { thread: Some(thread), after: None, ..at })
        } else if page.next.is_some() {
            let reached = page.reached.or(at.reached);
            Some(Position { page: page.next.clone(), thread: None, after: None, reached, ..at })
        } else if at.followed {
            walk.gap(
                None,
                None,
                "replies to threads begun before this range are included only for the threads you follow".into(),
            );
            None
        } else {
            after_room(&mut walk, &at.room)
        };
        let Some(next) = next else { return Ok(walk.answer(None, earlier, None)) };
        at = next;
        if walk.found.len() >= query.limit || Instant::now() >= soft {
            let next = resume(at, 0, &walk);
            return Ok(walk.answer(Some(next), earlier, None));
        }
    }
}

/// The next room, else the followed threads when the range has a start.
fn after_room(walk: &mut Walk<'_>, rid: &str) -> Option<Position> {
    let followed = Position { followed: true, ..Default::default() };
    walk.room_after(rid)
        .or_else(|| (walk.threads_apart && walk.span.since.is_some() && !walk.offline).then_some(followed))
}

fn on_this_computer(fault: &Fault) -> String {
    format!("{fault}; only the messages already on this computer are shown")
}

fn gives_up(stalls: u8, at: &Position, start: &Position) -> bool {
    stalls >= STALLS && at == start
}

impl Reader {
    /// The server's page at a position.
    async fn page(
        &mut self,
        print: &str,
        at: &Position,
        room: Option<&ReadRoom>,
        span: Span,
    ) -> Result<Arc<Chunk>, Fault> {
        let key = serde_json::to_string(&(print, &at.room, at.followed, &at.page)).expect("page key");
        if let Some(kept) = self.page.as_ref().filter(|kept| kept.key == key && kept.at.elapsed() < FRESH) {
            return Ok(kept.chunk.clone());
        }
        let answer = match room {
            Some(room) => self.source.page(room, span, at.page.as_deref()).await,
            None => self.source.followed(span.since.unwrap_or(span.until), at.page.as_deref()).await,
        };
        let chunk = Arc::new(self.heard(answer)?);
        self.page = Some(Kept { key, at: Instant::now(), chunk: chunk.clone() });
        Ok(chunk)
    }

    async fn thread(&mut self, print: &str, thread: &(String, String), span: Span) -> Result<Arc<Chunk>, Fault> {
        let readable = |r: &&ReadRoom| r.row.rid == thread.0 && !r.row.encrypted;
        if !self.rooms.iter().any(|r| readable(&r)) {
            return Ok(Arc::default());
        }
        let key = serde_json::to_string(&(print, thread)).expect("thread key");
        if let Some(kept) = self.thread.as_ref().filter(|kept| kept.key == key && kept.at.elapsed() < FRESH) {
            return Ok(kept.chunk.clone());
        }
        let answer = self.source.thread(&thread.0, &thread.1, span).await;
        let chunk = Arc::new(self.heard(answer)?);
        self.thread = Some(Kept { key, at: Instant::now(), chunk: chunk.clone() });
        Ok(chunk)
    }
}
