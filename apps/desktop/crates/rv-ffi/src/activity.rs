//! The Activity view for SwiftUI (`rv_core::activity`): every signed-in
//! account's mentions of me, replies in my threads and reactions to my
//! messages, then the rooms whose unread mentions no stored message shows.

use rv_core::activity::Kind;
use rv_core::supervisor;

use crate::{Chat, Client, blocking};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ActivityKind {
    Mention,
    Reply,
    Reaction,
}

/// A room with unread mentions the device holds no message for.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ActivityRoom {
    /// `Account::key`.
    pub account: String,
    /// The server's label, for a view gathering several accounts.
    pub server: String,
    pub rid: String,
    pub room: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ActivityItem {
    pub account: String,
    pub server: String,
    pub kind: ActivityKind,
    pub rid: String,
    pub room: String,
    pub message_id: String,
    /// The thread a reply belongs to: it opens there.
    pub thread_id: Option<String>,
    pub author: String,
    /// The message's words, on one line.
    pub text: String,
    pub ts: i64,
    /// A reaction's other reactors and emojis (glyphs where known).
    pub reactors: Vec<String>,
    pub emojis: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ActivityView {
    pub rooms: Vec<ActivityRoom>,
    pub items: Vec<ActivityItem>,
    /// More than one account shows: each entry names its server.
    pub several: bool,
}

#[uniffi::export]
impl Client {
    /// Every running account's Activity view, as one.
    pub async fn activity(&self) -> ActivityView {
        let accounts = self.accounts.clone();
        let merged = blocking(move || accounts.activity()).await;
        ActivityView {
            several: merged.several,
            rooms: merged
                .rooms
                .into_iter()
                .map(|(info, room)| ActivityRoom {
                    account: supervisor::key(&info),
                    server: supervisor::server_label(&info),
                    rid: room.rid,
                    room: room.room,
                    count: room.count,
                })
                .collect(),
            items: merged.items.into_iter().map(|(info, item)| activity_item(&info, item)).collect(),
        }
    }
}

fn activity_item(info: &rv_core::session::SessionInfo, item: rv_core::activity::Item) -> ActivityItem {
    let row = item.message;
    let text = row.text.unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    ActivityItem {
        account: supervisor::key(info),
        server: supervisor::server_label(info),
        kind: match item.kind {
            Kind::Mention => ActivityKind::Mention,
            Kind::Reply => ActivityKind::Reply,
            Kind::Reaction => ActivityKind::Reaction,
        },
        rid: row.rid,
        room: item.room,
        message_id: row.id,
        thread_id: row.thread_id,
        author: item.author_label.or(row.author).unwrap_or_default(),
        text,
        ts: row.ts,
        reactors: item.reactors,
        emojis: item
            .emojis
            .iter()
            .map(|code| rv_core::emoji::unicode(code).map_or_else(|| code.clone(), str::to_owned))
            .collect(),
    }
}

#[derive(uniffi::Record)]
pub struct TeamsNotification {
    pub item: ActivityItem,
    pub unread: bool,
    pub tag: bool,
}

#[uniffi::export]
impl Chat {
    pub async fn teams_activity(&self) -> Result<Vec<TeamsNotification>, crate::model::RvError> {
        let session = self.session.clone();
        let rows = crate::on_tokio(async move { session.teams_activity().await }).await?;
        Ok(rows
            .into_iter()
            .map(|row| TeamsNotification {
                item: activity_item(&self.session.info, row.item),
                unread: row.unread,
                tag: row.tag,
            })
            .collect())
    }
}
