//! Reads one saved account beside whatever holds its profile: requests that
//! only read, over a private in-memory copy of its store. No socket, no outbox,
//! no presence, no read receipt, and no credential written back.

mod source;
mod walk;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

pub use walk::{Answer, Budget, Found, Gap, Query};

use crate::rest::{RestError, is_token_rejected};
use crate::session::SessionInfo;
use crate::store::{MessageRow, RoomRow};
use crate::teams::auth::Tokens;
use crate::whatsapp_session::KeySource;
use source::{Chunk, Source};

/// How long the room list, or a page a walk is still in, serves again.
const FRESH: Duration = Duration::from_secs(60);

/// Why an account could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    SignedOut,
    Offline,
    /// Too many requests, or an answer slower than the call: worth asking again.
    Paused(Option<u64>),
    Refused(u16),
    Failed(u16),
    /// The account cannot be read on this computer at all.
    Unavailable(&'static str),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SignedOut => {
                write!(f, "the server refused the saved sign-in; open RocketVibe on this account to renew it")
            }
            Self::Offline => write!(f, "the server could not be reached"),
            Self::Paused(_) => write!(f, "the server is limiting requests or answering slowly; try again in a minute"),
            Self::Refused(status) => write!(f, "the server refused access (HTTP {status})"),
            Self::Failed(status) if *status >= 400 => write!(f, "the server failed (HTTP {status})"),
            Self::Failed(_) => write!(f, "the server gave an unexpected answer"),
            Self::Unavailable(reason) => write!(f, "{reason}"),
        }
    }
}

impl From<&RestError> for Fault {
    fn from(e: &RestError) -> Self {
        let named =
            |codes: &[&str]| [&e.error, &e.error_type].into_iter().flatten().any(|code| codes.contains(&code.as_str()));
        if is_token_rejected(e) {
            Self::SignedOut
        } else if e.status == 429 || named(&["ratelimited", "error-too-many-requests"]) {
            Self::Paused(e.retry_after)
        } else if e.status == 0 {
            Self::Offline
        } else if matches!(e.status, 401 | 403 | 404)
            || named(&["channel_not_found", "not_in_channel", "error-room-not-found", "error-not-allowed"])
        {
            Self::Refused(e.status)
        } else {
            Self::Failed(e.status)
        }
    }
}

/// Why a read answered nothing at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    UnknownRoom,
    Encrypted,
    /// The cursor is not one of this query's.
    Cursor,
    Fault(Fault),
}

#[derive(Debug, Clone)]
pub struct ReadRoom {
    pub row: RoomRow,
    /// Closed in the app: left out of its room list.
    pub hidden: bool,
    /// No message of the room is newer, when the server settles it.
    pub(crate) quiet: Option<i64>,
}

struct Kept {
    key: String,
    at: Instant,
    chunk: Arc<Chunk>,
}

pub struct Reader {
    info: SessionInfo,
    source: Source,
    rooms: Vec<ReadRoom>,
    refreshed: Option<Instant>,
    /// The rooms come from this computer's copy, the server having failed.
    stale: Option<Fault>,
    page: Option<Kept>,
    thread: Option<Kept>,
    signed_out: bool,
}

impl Reader {
    /// `path` is the account's store, or a WhatsApp account's sealed state.
    /// Must run inside a tokio runtime.
    pub fn open(info: SessionInfo, path: &Path, keys: KeySource) -> Result<Self, Fault> {
        let teams = crate::teams::session(&info).map(|session| Tokens::detached(&session, Default::default()));
        Self::open_on(info, path, keys, teams)
    }

    pub fn open_on(info: SessionInfo, path: &Path, keys: KeySource, teams: Option<Arc<Tokens>>) -> Result<Self, Fault> {
        let source = Source::open(&info, path, keys, teams)?;
        Ok(Self {
            info,
            source,
            rooms: Vec::new(),
            refreshed: None,
            stale: None,
            page: None,
            thread: None,
            signed_out: false,
        })
    }

    pub fn info(&self) -> &SessionInfo {
        &self.info
    }

    /// The server refused the sign-in this reader was opened with.
    pub fn signed_out(&self) -> bool {
        self.signed_out
    }

    fn heard<T>(&mut self, answer: Result<T, Fault>) -> Result<T, Fault> {
        self.signed_out |= matches!(answer, Err(Fault::SignedOut));
        answer
    }

    /// The rooms, by id, read again from the server unless they just were.
    async fn refresh(&mut self, force: bool) -> Result<(), Fault> {
        if !force && self.refreshed.is_some_and(|at| at.elapsed() < FRESH) {
            return Ok(());
        }
        self.refreshed = None;
        let answer = self.source.refresh().await;
        self.stale = self.heard(answer).err();
        self.rooms = self.source.rooms(self.stale.is_none())?;
        self.rooms.sort_by(|a, b| a.row.rid.cmp(&b.row.rid));
        match &self.stale {
            Some(fault @ (Fault::Paused(_) | Fault::Unavailable(_))) => Err(fault.clone()),
            Some(fault) if self.rooms.is_empty() => Err(fault.clone()),
            Some(_) => Ok(()),
            None => {
                self.refreshed = Some(Instant::now());
                Ok(())
            }
        }
    }

    /// The rooms the app lists, latest activity first, and why they are only
    /// this computer's copy when the server could not list them.
    pub async fn rooms(&mut self) -> Result<(Vec<RoomRow>, Option<Fault>), Fault> {
        self.refresh(true).await?;
        let mut rooms: Vec<RoomRow> = self.rooms.iter().filter(|r| !r.hidden).map(|r| r.row.clone()).collect();
        rooms.sort_by(|a, b| b.last_ts.cmp(&a.last_ts).then_with(|| a.rid.cmp(&b.rid)));
        Ok((rooms, self.stale.clone()))
    }

    pub fn room_name(&self, rid: &str) -> Option<&str> {
        self.rooms.iter().find(|r| r.row.rid == rid).map(|r| r.row.name.as_str())
    }

    fn readable(&self, rid: &str) -> Result<&ReadRoom, ReadError> {
        let room = self.rooms.iter().find(|r| r.row.rid == rid).ok_or(ReadError::UnknownRoom)?;
        if room.row.encrypted { Err(ReadError::Encrypted) } else { Ok(room) }
    }

    /// The rooms, with `rid` among them if it is anywhere: a room joined since
    /// the last refresh is looked for once more.
    async fn find(&mut self, rid: &str) -> Result<ReadRoom, ReadError> {
        self.refresh(false).await.map_err(ReadError::Fault)?;
        if self.readable(rid) == Err(ReadError::UnknownRoom) {
            self.refresh(true).await.map_err(ReadError::Fault)?;
        }
        self.readable(rid).cloned()
    }

    /// The messages of a room matching `text`: the server's own search, or for
    /// WhatsApp the messages kept on this computer.
    pub async fn search(&mut self, rid: &str, text: &str) -> Result<Vec<MessageRow>, ReadError> {
        self.find(rid).await?;
        let answer = self.source.search(rid, text).await;
        let mut rows = self.heard(answer).map_err(ReadError::Fault)?;
        rows.retain(|row| row.rid == rid);
        Ok(rows)
    }

    /// One page of a walk through one room or all of them, newest first inside
    /// each room, between two instants.
    pub async fn read(&mut self, query: &Query, budget: Budget) -> Result<Answer, ReadError> {
        walk::read(self, query, budget).await
    }
}

impl PartialEq for ReadRoom {
    fn eq(&self, other: &Self) -> bool {
        self.row == other.row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_told_apart_from_a_lost_connection_and_a_rate_limit() {
        let error = |status, error: Option<&str>, understood| RestError {
            status,
            error: error.map(str::to_owned),
            understood,
            ..RestError::network("private detail".into())
        };
        for (e, fault) in [
            (error(401, None, true), Fault::SignedOut),
            (error(401, None, false), Fault::Refused(401)),
            (error(0, None, false), Fault::Offline),
            (error(429, None, false), Fault::Paused(None)),
            (error(400, Some("error-too-many-requests"), true), Fault::Paused(None)),
            (error(200, Some("not_in_channel"), true), Fault::Refused(200)),
            (error(502, None, false), Fault::Failed(502)),
        ] {
            assert_eq!(Fault::from(&e), fault);
            assert!(!fault.to_string().contains("private"));
        }
    }
}
