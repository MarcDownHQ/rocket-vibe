use std::fs::File;
use std::sync::Arc;
use std::time::Duration;

use rv_core::provider::Chat;
use rv_core::session::{Connection, SessionInfo};
use rv_core::store::{MessageRow, RoomRow};
use rv_core::supervisor::{self, Supervisor};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::Options;
use super::tools::{Call, Tool};
use crate::secrets;

type ToolResult<T> = Result<T, &'static str>;

pub struct Desktop {
    sessions: Supervisor,
    lock: Option<File>,
}

fn account_id(info: &SessionInfo) -> String {
    let digest = Sha256::digest(secrets::account_key(info).as_bytes());
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

fn account(info: &SessionInfo) -> Value {
    json!({"id": account_id(info), "username": info.username, "provider": info.genre(), "server": supervisor::server_label(info)})
}

impl Desktop {
    pub fn new() -> Self {
        let (sessions, _) = Supervisor::new(crate::runtime().handle().clone(), Arc::new(crate::window::start_chat));
        Self { sessions, lock: None }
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

    pub async fn call(&mut self, call: Call<'_>, options: &Options) -> ToolResult<Value> {
        let saved = secrets::saved_accounts().await;
        let mut allowed = saved.iter().filter(|info| options.account.as_ref().is_none_or(|id| *id == account_id(info)));
        if call.tool == Tool::Accounts {
            return Ok(json!({"accounts":allowed.map(account).collect::<Vec<_>>()}));
        }
        let info = allowed
            .find(|i| account_id(i) == call.account)
            .ok_or("Account unavailable. Check list_accounts and the desktop keyring.")?;
        if self.lock.is_none() {
            let lock = super::profile_lock().map_err(|_| "Cannot open the profile lock")?;
            lock.try_lock().map_err(|_| "Close other Rocket Vibe instances using this profile first")?;
            self.lock = Some(lock);
        }
        let chat = self.sessions.open(info).map_err(|_| "Could not open the saved account")?;
        self.sessions.set_active(None);
        let rooms = rooms(&chat).await?;
        if call.tool == Tool::Rooms {
            return Ok(room_page(rooms, &call));
        }
        let room = rooms.iter().find(|r| r.rid == call.room).ok_or("Unknown room for this account")?;
        if room.encrypted {
            return Err("Open encrypted rooms in the desktop interface");
        }
        match call.tool {
            Tool::Read => read(&chat, room, call.limit).await,
            Tool::Search => search(&chat, &call).await,
            Tool::Send if options.allow_send => send(&chat, room, call.text).await,
            _ => Err("Tool unavailable"),
        }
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

fn room_page(rooms: Vec<RoomRow>, call: &Call<'_>) -> Value {
    let query = call.query.to_lowercase();
    let mut matching = rooms.into_iter().filter(|r| r.name.to_lowercase().contains(&query)).skip(call.offset);
    let page: Vec<_> = matching
        .by_ref()
        .take(call.limit)
        .map(|r| {
            json!({"id": r.rid, "name": r.name, "kind": r.kind, "unread": r.unread, "mentions": r.mentions,
            "encrypted": r.encrypted, "readOnly": r.read_only})
        })
        .collect();
    json!({"rooms":page, "nextOffset":matching.next().map(|_| call.offset + call.limit)})
}

fn message(row: MessageRow) -> Value {
    json!({"id":row.id, "author":row.author, "authorId":row.author_id, "timestampMs":row.ts,
        "text":row.text, "threadId":row.thread_id, "outbox":row.outbox_status})
}

async fn read(chat: &Chat, room: &RoomRow, limit: usize) -> ToolResult<Value> {
    let rid = room.rid.as_str();
    let unavailable = "Could not refresh messages";
    let rows = match chat {
        Chat::Legacy(s) => {
            s.sync.load_history(rid, &room.kind, None).await.map_err(|_| unavailable)?;
            s.store.messages(rid, limit as i64)
        }
        Chat::Native(s) => {
            s.history(rid, false).await.map_err(|_| unavailable)?;
            s.store
                .messages(rid, limit)
                .map_err(|_| unavailable)?
                .into_iter()
                .map(|r| r.presentation(rid, &s.info.user_id))
                .collect()
        }
        Chat::WhatsApp(s) => {
            let rows = s.timeline(rid);
            let start = rows.len().saturating_sub(limit);
            rows.into_iter().skip(start).map(|d| d.row).collect()
        }
    };
    Ok(json!({"messages":rows.into_iter().map(message).collect::<Vec<_>>()}))
}

async fn search(chat: &Chat, call: &Call<'_>) -> ToolResult<Value> {
    let hits: Vec<_> = if let Chat::WhatsApp(s) = chat {
        let query = call.query.to_lowercase();
        s.timeline(call.room)
            .into_iter()
            .rev()
            .map(|d| d.row)
            .filter(|r| r.text.as_ref().is_some_and(|text| text.to_lowercase().contains(&query)))
            .take(call.limit)
            .map(message)
            .collect()
    } else {
        chat.search(call.room, call.query)
            .await
            .map_err(|_| "Room search unavailable")?
            .iter()
            .filter(|m| m.rid == call.room)
            .take(call.limit)
            .map(|m| message(MessageRow::from(m)))
            .collect()
    };
    Ok(json!({"messages":hits}))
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
