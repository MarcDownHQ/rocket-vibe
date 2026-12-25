use std::collections::HashMap;
use std::fs::File;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Local, SecondsFormat, TimeZone};
use rv_core::normalize::ENCRYPTED_TYPE;
use rv_core::provider::Chat;
use rv_core::reader::{Answer, Budget, Fault, Query, ReadError, Reader};
use rv_core::session::{Connection, SessionInfo};
use rv_core::store::{MessageRow, RoomRow};
use rv_core::supervisor::{self, Supervisor};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::Options;
use super::tools::{Call, Tool};
use crate::secrets;

type ToolResult<T> = Result<T, &'static str>;

/// Inside the 30 seconds a tool call has.
const BUDGET: Budget = Budget { soft: Duration::from_secs(18), hard: Duration::from_secs(26) };

pub struct Desktop {
    sessions: Supervisor,
    lock: Option<File>,
    readers: HashMap<String, Reader>,
}

fn account_id(info: &SessionInfo) -> String {
    let digest = Sha256::digest(secrets::account_key(info).as_bytes());
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

fn account(info: &SessionInfo) -> Value {
    json!({"id": account_id(info), "username": info.username, "provider": info.genre(), "server": supervisor::server_label(info)})
}

/// Whether a reader opened with `held` still reads the account as saved now. A
/// Teams one renews its own access: the refresh token the app rotates in the
/// meantime changes nothing for it.
fn current(held: &SessionInfo, saved: &SessionInfo) -> bool {
    held == saved || (held.teams.is_some() && saved.teams.is_some() && held.user_id == saved.user_id)
}

impl Desktop {
    pub fn new() -> Self {
        let (sessions, _) =
            Supervisor::new(crate::runtime().handle().clone(), Arc::new(rv_desktop::accounts::start_chat));
        Self { sessions, lock: None, readers: HashMap::new() }
    }

    pub async fn shutdown(&self) {
        let chats: Vec<_> =
            self.sessions.running().iter().filter_map(|i| self.sessions.chat(&supervisor::key(i))).collect();
        self.sessions.shutdown();
        for chat in chats {
            if let Chat::WhatsApp(session) = chat {
                session.exited(Duration::from_secs(3)).await;
            }
        }
    }

    pub async fn call(&mut self, call: Call<'_>, options: &Options) -> Result<Value, String> {
        let saved = secrets::saved_accounts().await;
        let mut allowed = saved.iter().filter(|info| options.account.as_ref().is_none_or(|id| *id == account_id(info)));
        if call.tool == Tool::Accounts {
            return Ok(json!({"accounts":allowed.map(account).collect::<Vec<_>>()}));
        }
        let info = allowed
            .find(|i| account_id(i) == call.account)
            .ok_or("Account unavailable. Check list_accounts and the desktop keyring.")?;
        if call.tool == Tool::Send {
            if !options.allow_send {
                return Err("Tool unavailable".into());
            }
            return Ok(self.send(info, &call).await?);
        }
        let reader = self.reader(info)?;
        let answer = match call.tool {
            Tool::Rooms => list_rooms(reader, &call).await,
            Tool::Search => search(reader, &call).await,
            _ => read(reader, &call).await,
        };
        if reader.signed_out() {
            self.readers.remove(call.account);
        }
        answer
    }

    /// Reads beside the app: neither the profile lock nor a session.
    fn reader(&mut self, info: &SessionInfo) -> Result<&mut Reader, String> {
        let id = account_id(info);
        if self.readers.get(&id).is_some_and(|reader| !current(reader.info(), info)) {
            self.readers.remove(&id);
        }
        match self.readers.entry(id) {
            std::collections::hash_map::Entry::Occupied(held) => Ok(held.into_mut()),
            std::collections::hash_map::Entry::Vacant(free) => {
                let path = rv_desktop::accounts::database_path(info);
                let reader = Reader::open(info.clone(), &path, secrets::whatsapp_keys()).map_err(sentence)?;
                Ok(free.insert(reader))
            }
        }
    }

    async fn send(&mut self, info: &SessionInfo, call: &Call<'_>) -> ToolResult<Value> {
        if self.lock.is_none() {
            let lock = super::profile_lock().map_err(|_| "Cannot open the profile lock")?;
            lock.try_lock().map_err(|_| "Close other RocketVibe instances using this profile before sending")?;
            self.lock = Some(lock);
        }
        let chat = self.sessions.open(info).map_err(|_| "Could not open the saved account")?;
        self.sessions.set_active(None);
        let rooms = rooms(&chat).await?;
        let room = rooms.iter().find(|r| r.rid == call.room).ok_or(UNKNOWN_ROOM)?;
        if room.encrypted {
            return Err(ENCRYPTED);
        }
        send(&chat, room, call.text).await
    }
}

const UNKNOWN_ROOM: &str = "Unknown room for this account";
const ENCRYPTED: &str = "Open encrypted rooms in the desktop interface";

fn sentence(fault: Fault) -> String {
    format!("Could not read the account: {fault}")
}

fn refusal(e: ReadError) -> String {
    match e {
        ReadError::UnknownRoom => UNKNOWN_ROOM.into(),
        ReadError::Encrypted => ENCRYPTED.into(),
        ReadError::Cursor => {
            "This cursor belongs to another query. Repeat the arguments of the page it came from, or start over \
             without it."
                .into()
        }
        ReadError::Fault(fault) => sentence(fault),
    }
}

async fn rooms(chat: &Chat) -> ToolResult<Vec<RoomRow>> {
    match chat {
        Chat::Legacy(s) => {
            s.sync.catch_up_global().await.map_err(|_| "Could not refresh rooms")?;
            Ok(s.store.rooms())
        }
        Chat::Native(s) => {
            let mut updates = s.events();
            while s.status().connection != Connection::Online {
                if s.is_closed()
                    || s.status().error.is_some()
                    || matches!(updates.recv().await, Err(tokio::sync::broadcast::error::RecvError::Closed))
                {
                    return Err("Vibez session unavailable");
                }
            }
            s.room_rows().map_err(|_| "Could not read rooms")
        }
        Chat::WhatsApp(s) => {
            let mut updates = s.subscribe();
            while s.connection() != Connection::Online {
                if s.is_closed() || updates.changed().await.is_err() {
                    return Err("WhatsApp session unavailable");
                }
            }
            Ok(s.room_rows().as_ref().clone())
        }
    }
}

fn time(ms: i64) -> Option<String> {
    let at = Local.timestamp_millis_opt(ms).single().filter(|_| ms > 0)?;
    Some(at.to_rfc3339_opts(SecondsFormat::Millis, false))
}

async fn list_rooms(reader: &mut Reader, call: &Call<'_>) -> Result<Value, String> {
    let (rooms, stale) = reader.rooms().await.map_err(sentence)?;
    Ok(room_page(rooms, stale, call))
}

fn room_page(rooms: Vec<RoomRow>, stale: Option<Fault>, call: &Call<'_>) -> Value {
    let query = call.query.to_lowercase();
    let named = rooms.into_iter().filter(|r| r.name.to_lowercase().contains(&query));
    let dated = call.since.is_some() || call.until.is_some();
    let (undated, rooms): (Vec<_>, Vec<_>) = named.partition(|r| dated && r.last_ts <= 0);
    let active = |r: &RoomRow| {
        call.since.is_none_or(|since| r.last_ts >= since) && call.until.is_none_or(|until| r.last_ts <= until)
    };
    let mut matching = rooms.into_iter().filter(active).skip(call.offset);
    let page: Vec<_> = matching
        .by_ref()
        .take(call.limit)
        .map(|r| {
            json!({"id": r.rid, "name": r.name, "kind": r.kind, "unread": r.unread, "mentions": r.mentions,
            "encrypted": r.encrypted, "readOnly": r.read_only, "lastActivity": time(r.last_ts)})
        })
        .collect();
    let mut value = json!({"rooms":page, "nextOffset":matching.next().map(|_| call.offset + call.limit)});
    if dated {
        value["undatedRooms"] = undated.len().into();
    }
    if let Some(fault) = stale {
        value["stale"] = format!("This computer's copy of the room list: {fault}").into();
    }
    value
}

fn message(row: MessageRow, room: &str) -> Value {
    let encrypted = row.system_type.as_deref() == Some(ENCRYPTED_TYPE);
    let attachments = row.attachments.as_deref().and_then(|list| serde_json::from_str::<Vec<Value>>(list).ok());
    json!({"id":row.id, "room":row.rid, "roomName":room, "author":row.author, "authorId":row.author_id,
        "timestampMs":row.ts, "time":time(row.ts), "text":row.text.filter(|_| !encrypted), "threadId":row.thread_id,
        "outbox":row.outbox_status, "event":row.system_type.filter(|_| !encrypted), "encrypted":encrypted,
        "attachments":attachments.map_or(0, |list| list.len())})
}

async fn read(reader: &mut Reader, call: &Call<'_>) -> Result<Value, String> {
    let query = Query {
        room: (!call.room.is_empty()).then(|| call.room.to_owned()),
        since: call.since,
        until: call.until,
        mine: call.mine,
        unsent: call.tool == Tool::Read,
        limit: call.limit,
        cursor: (!call.cursor.is_empty()).then(|| call.cursor.to_owned()),
    };
    let answer = reader.read(&query, BUDGET).await.map_err(refusal)?;
    Ok(message_page(answer, call.since))
}

fn message_page(answer: Answer, since: Option<i64>) -> Value {
    let gaps: Vec<_> = answer
        .gaps
        .into_iter()
        .map(|gap| {
            let (room, name) = gap.room.unzip();
            json!({"room":room, "roomName":name, "since":gap.since.and_then(time), "until":time(gap.until),
                "reason":gap.reason})
        })
        .collect();
    let messages: Vec<_> = answer.messages.into_iter().map(|found| message(found.row, &found.room)).collect();
    let mut value = json!({"messages":messages, "nextCursor":answer.next, "complete":answer.complete, "gaps":gaps,
        "since":since.and_then(time), "until":time(answer.until)});
    if let Some(wait) = answer.paused {
        value["paused"] = Fault::Paused(wait).to_string().into();
        value["retryAfterSeconds"] = wait.unwrap_or(60).into();
    }
    value
}

async fn search(reader: &mut Reader, call: &Call<'_>) -> Result<Value, String> {
    let hits = reader.search(call.room, call.query).await.map_err(refusal)?;
    let name = reader.room_name(call.room).unwrap_or_default().to_owned();
    let more = hits.len() > call.limit;
    let messages: Vec<_> = hits.into_iter().take(call.limit).map(|row| message(row, &name)).collect();
    Ok(json!({"messages":messages, "more":more}))
}

async fn send(chat: &Chat, room: &RoomRow, text: &str) -> ToolResult<Value> {
    if room.voice || (room.read_only && chat.native().is_none()) {
        return Err("Room does not accept text");
    }
    let rid = &room.rid;
    let id = match chat {
        Chat::Legacy(s) => {
            if s.too_long(rid, text).is_some() {
                return Err("Message is over the server's length limit");
            }
            let text = rv_core::compose::fenced(text);
            let id = s.outbox.enqueue(rid, &text, None);
            let outbox = s.outbox.clone();
            let flush = tokio::spawn(async move { outbox.process().await });
            let _ = tokio::time::timeout(Duration::from_secs(5), flush).await;
            Some(id)
        }
        Chat::Native(s) => {
            let membership = s
                .store
                .read_state(rid)
                .map_err(|_| "Could not read room membership")?
                .and_then(|state| state.membership_version);
            if room.read_only {
                s.refresh_room_access(rid).await.map_err(|_| "Could not check room permissions")?;
            }
            if !s.room_send_permitted(rid) {
                return Err("Room does not accept text");
            }
            Some(s.send_from_membership(rid, text, membership.as_deref()).map_err(|_| "Could not queue message")?)
        }
        Chat::WhatsApp(s) => {
            s.send(rid, text, None).map_err(|_| "Could not submit message")?;
            None
        }
    };
    Ok(json!({"room":rid,"status":"submitted","localId":id}))
}
