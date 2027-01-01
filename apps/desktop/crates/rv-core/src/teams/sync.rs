//! Teams into the store: the aggregator's chats and channels with their read
//! state, and each conversation's history, newest page first, older pages
//! reached through the backward link the service hands out.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::auth::Tokens;
use super::translate::{self, Directory, split_id, str_of};
use crate::normalize::Message;
use crate::rest::RestError;
use crate::store::Store;
use crate::sync::{HISTORY_PAGE, HistoryPage, RangePage};
use rv_teams::service::{self, FilesHome, Listing, Service, VIEW};

const PINNED_LOOKBACK: i64 = 200;
const OLDER_PAGES: usize = 20;
const EMPTY_PAGES: usize = 10;
const THREAD_PAGES: usize = 10;
/// Untitled groups whose members are read on their own, per catch-up and at once.
const NAMELESS_READ: usize = 40;
const NAMELESS_AT_ONCE: usize = 8;
const PREVIEW_LOOKBACK: usize = 20;
const PROFILE_BATCH: usize = 50;
const MENTION_NAMING: usize = 200;
const MENTION_ENOUGH: usize = 8;
const ROSTER_KEPT: std::time::Duration = std::time::Duration::from_secs(300);
const LISTED_FOR: std::time::Duration = std::time::Duration::from_secs(60);

/// An aggregator chat or channel, and the team (id, name) a channel belongs to.
type Entry = (Value, Option<(String, String)>);

pub use rv_teams::service::FileRef;

pub struct TeamsSync {
    store: Arc<Store>,
    pub service: Service,
    pub directory: Arc<Directory>,
    me: String,
    /// The backward link past the oldest page read per room; None once there is none left.
    older: Mutex<HashMap<String, Option<String>>>,
    /// The newest message id marked read per room: never marked backwards.
    marked: Mutex<HashMap<String, i64>>,
    /// Each room's aggregator entry and team, to rebuild its row when a message arrives.
    entries: Mutex<HashMap<String, Entry>>,
    /// The chat service's conversation list and when it was read.
    listed: Mutex<Option<(std::time::Instant, Vec<Value>)>>,
    /// The members of the untitled groups read on their own, none for a refused one.
    group_people: Mutex<HashMap<String, Vec<Value>>>,
    /// One-to-one chats opened here before their first message: no list has them yet.
    pending: Mutex<HashMap<String, Value>>,
    invitations: Mutex<HashMap<String, rv_teams::calling::MeetingJoin>>,
    /// Chats Teams marks hidden that were opened here: listed again for this session.
    revealed: Mutex<HashSet<String>>,
    /// The handle (sign-in name) each person a people search found goes by, to their MRI.
    found: Mutex<HashMap<String, String>>,
    suggested_groups: Mutex<HashMap<Vec<String>, String>>,
    /// Where presence subscriptions point: the chat registration's push path and id.
    presence_route: Mutex<Option<(String, String)>>,
    /// Whether the chat socket, which the calls' pushes come through, is up.
    socket: tokio::sync::watch::Sender<bool>,
    /// The account's sockets, until it is closed.
    live: Mutex<Option<super::live::LiveHandle>>,
    /// Whether this connection holds my status online ("Keep my status online").
    keep_online: AtomicBool,
    /// Whether stored rows showing people by id were named this session.
    named_stored: AtomicBool,
    /// How far the other members read each room read so far: (MRI, arrival time).
    read_positions: Mutex<HashMap<String, Vec<(String, i64)>>>,
    /// The activity feed as last read, and when.
    pub(crate) feed: tokio::sync::Mutex<Option<(std::time::Instant, Arc<Vec<Value>>)>>,
    /// Thread roots the chat service would not hand out this session.
    pub(crate) unreachable_roots: Mutex<std::collections::HashSet<String>>,
    /// The last message each room listed when what it missed was read for a push.
    filled: Mutex<HashMap<String, i64>>,
    /// Each room's members as read for `@` completion, and when.
    rosters: Mutex<HashMap<String, (std::time::Instant, Vec<String>)>>,
}

impl TeamsSync {
    pub fn new(store: Arc<Store>, tokens: Arc<Tokens>, me: &str, me_name: &str) -> Self {
        let directory = Arc::new(Directory::default());
        directory.remember(me, me_name);
        TeamsSync {
            store,
            service: Service::new(tokens, me, directory.clone()),
            directory,
            me: me.to_owned(),
            older: Mutex::default(),
            marked: Mutex::default(),
            entries: Mutex::default(),
            listed: Mutex::default(),
            group_people: Mutex::default(),
            pending: Mutex::default(),
            invitations: Mutex::default(),
            revealed: Mutex::default(),
            found: Mutex::default(),
            suggested_groups: Mutex::default(),
            presence_route: Mutex::default(),
            socket: tokio::sync::watch::channel(true).0,
            live: Mutex::default(),
            keep_online: AtomicBool::new(true),
            named_stored: AtomicBool::new(false),
            read_positions: Mutex::default(),
            feed: tokio::sync::Mutex::default(),
            unreachable_roots: Mutex::default(),
            filled: Mutex::default(),
            rosters: Mutex::default(),
        }
    }

    /// Reads how far each member read `rid` (Teams' consumption horizons) and,
    /// when it moved, has the room's views draw their receipt again.
    pub async fn refresh_read_positions(&self, rid: &str) {
        let Ok(positions) = self.service.read_positions(rid).await else { return };
        let changed = self.read_positions.lock().unwrap().insert(rid.to_owned(), positions.clone()) != Some(positions);
        if changed {
            self.store.write(|w| w.touch_room(rid));
        }
    }

    /// The "Seen" / "Seen by" line under my latest message of a room, from
    /// the other members' read positions; None before they were read or
    /// when nobody else reached it.
    pub fn read_receipt(
        &self,
        rid: &str,
        rows: &[crate::store::MessageRow],
        direct: bool,
    ) -> Option<crate::native::receipts::Receipt> {
        use crate::native::receipts::{Candidate, receipt};
        let positions = self.read_positions.lock().unwrap().get(rid).cloned()?;
        let marks: Vec<rv_protocol::live::ReadMark> = positions
            .into_iter()
            .map(|(user_id, at)| rv_protocol::live::ReadMark { user_id, root_position: at.to_string() })
            .collect();
        let candidates = rows.iter().map(|row| Candidate {
            id: &row.id,
            author_id: &row.author_id,
            position: split_id(&row.id).map(|(_, server)| server),
            system: row.system_type.is_some(),
            reply: row.thread_id.as_deref().is_some_and(|t| t != row.id),
            pending: row.outbox_status.is_some(),
        });
        receipt(candidates, &self.me, &marks, direct, |mri| self.directory.name(mri))
    }

    /// The chat's notes page, named by the `FileAdd` event Teams posted when they
    /// were created; a chat whose event the store never kept has none here.
    pub fn notes_page(&self, rid: &str) -> Option<rv_teams::notes::Page> {
        self.store.latest_system_text(rid, rv_teams::notes::CREATED).as_deref().and_then(rv_teams::notes::page)
    }

    /// The chat's notes as markdown; the revision is the page's sequence number.
    pub async fn notes(&self, rid: &str) -> Result<crate::notes::Notes, RestError> {
        let page = self.notes_page(rid).ok_or_else(|| RestError::incomplete("notes: none in this chat"))?;
        Ok(notes_of(self.service.notes(&page).await?))
    }

    /// Saves the chat's notes over `revision`, rewriting the paragraphs that
    /// changed through Fluid's delta stream.
    pub async fn save_notes(
        &self,
        rid: &str,
        markdown: &str,
        revision: &str,
    ) -> Result<crate::notes::Notes, RestError> {
        let page = self.notes_page(rid).ok_or_else(|| RestError::incomplete("notes: none in this chat"))?;
        let expected = revision.parse::<i64>().map_err(|_| RestError::incomplete("notes: revision"))?;
        self.service.save_notes(&page, expected, markdown).await.map(notes_of)
    }

    /// The newest message id of the room, stored or listed by the aggregator,
    /// when newer than the last one marked read. The listed one counts the
    /// events the store never keeps, which a horizon must still pass. A room
    /// marked unread in Teams since is marked read again.
    pub(crate) fn unmarked_newest(&self, rid: &str) -> Option<i64> {
        let stored = self
            .store
            .messages(rid, HISTORY_PAGE)
            .iter()
            .filter_map(|m| split_id(&m.id))
            .filter_map(|(_, id)| id.parse::<i64>().ok())
            .max();
        let marked = self.marked.lock().unwrap().get(rid).copied();
        let entries = self.entries.lock().unwrap();
        let entry = entries.get(rid).map(|(entry, _)| entry);
        let newest = stored.max(entry.and_then(translate::last_id))?;
        let read = marked.is_some_and(|before| {
            newest <= before && !entry.is_some_and(|entry| translate::unread_again(entry, before))
        });
        (!read).then_some(newest)
    }

    /// Whether I marked the room unread in Teams.
    pub(crate) fn marked_unread(&self, rid: &str) -> bool {
        self.entries.lock().unwrap().get(rid).is_some_and(|(entry, _)| translate::marked_unread(entry))
    }

    /// Notes the room read up to `id`, its row read at once.
    pub(crate) fn note_marked(&self, rid: &str, id: i64) {
        self.marked.lock().unwrap().insert(rid.to_owned(), id);
        *self.listed.lock().unwrap() = None;
        let read = self.entries.lock().unwrap().get_mut(rid).map(|(entry, team)| {
            translate::read_up_to(entry, id);
            (entry.clone(), team.clone())
        });
        if let Some((_, sub)) = read.and_then(|(entry, team)| self.row(&entry, team.as_ref())) {
            self.store.write(|w| w.upsert_subscription(&sub));
        }
    }

    pub fn me(&self) -> &str {
        &self.me
    }

    pub(crate) fn store(&self) -> &Store {
        &self.store
    }

    /// An image on Teams' object store, with the skype token.
    pub async fn fetch_image(&self, url: &str) -> Result<(Vec<u8>, String), RestError> {
        if crate::teams::translate::is_graph_share(url) {
            return self.service.fetch_share_preview(url).await;
        }
        self.service.fetch_image(url).await
    }

    /// The parent team id of a channel room, if known; None for a chat (no team).
    pub(crate) fn team_of(&self, rid: &str) -> Option<String> {
        self.entries.lock().unwrap().get(rid).and_then(|(_, team)| team.as_ref()).map(|(id, _)| id.clone())
    }

    /// Where a room's files go: its team's Graph group when the aggregator
    /// named it (a channel), or my OneDrive (a chat).
    fn files_home(&self, rid: &str) -> (bool, Option<String>) {
        let entries = self.entries.lock().unwrap();
        match entries.get(rid) {
            Some((entry, Some(_))) => (true, str_of(entry, "groupId").map(str::to_owned)),
            _ => (false, None),
        }
    }

    /// The Graph group of a channel's team, as the aggregator named it.
    fn known_group(&self, channel: &str) -> Option<String> {
        self.entries
            .lock()
            .unwrap()
            .get(channel)
            .and_then(|(entry, team)| team.as_ref().and_then(|_| str_of(entry, "groupId")).map(str::to_owned))
    }

    /// The chat service's conversation list, walked again at most every
    /// `LISTED_FOR`: an event from a conversation the list never files (a
    /// `48:` call log) asks for a catch-up each time.
    async fn listed_conversations(&self) -> Listing {
        if let Some((at, listed)) = self.listed.lock().unwrap().as_ref()
            && at.elapsed() < LISTED_FOR
        {
            return Listing { rows: listed.clone(), complete: true };
        }
        let listing = self.service.conversations().await.unwrap_or_default();
        if listing.complete {
            *self.listed.lock().unwrap() = Some((std::time::Instant::now(), listing.rows.clone()));
        }
        listing
    }

    /// Every chat and channel: the aggregator's snapshot, and the chats only
    /// the chat service's own list holds (best effort), the unknown people
    /// of every chat named from their profiles. The flag is false when the
    /// chat service's list was refused or cut, and rooms may be missing.
    async fn listing(&self) -> Result<(HashMap<String, Entry>, bool), RestError> {
        let snapshot = self.service.snapshot().await?;
        let mut entries = HashMap::new();
        for chat in snapshot.get("chats").and_then(Value::as_array).into_iter().flatten() {
            if let Some(rid) = str_of(chat, "id") {
                entries.insert(rid.to_owned(), (chat.clone(), None));
            }
        }
        for team in snapshot.get("teams").and_then(Value::as_array).into_iter().flatten() {
            let (Some(id), Some(name)) = (str_of(team, "id"), str_of(team, "displayName")) else { continue };
            for channel in team.get("channels").and_then(Value::as_array).into_iter().flatten() {
                if let Some(rid) = str_of(channel, "id") {
                    entries.insert(rid.to_owned(), (channel.clone(), Some((id.to_owned(), name.to_owned()))));
                }
            }
        }
        let Listing { rows: listed, complete } = self.listed_conversations().await;
        for chat in listed.iter().filter_map(translate::listed_chat) {
            let Some(rid) = str_of(&chat, "id").map(str::to_owned) else { continue };
            if let Some((entry, _)) = entries.get_mut(&rid) {
                translate::catch_up_listed(entry, &chat);
                continue;
            }
            entries.insert(rid, (chat, None));
        }
        {
            let mut pending = self.pending.lock().unwrap();
            pending.retain(|rid, _| !entries.contains_key(rid));
            for (rid, chat) in pending.iter() {
                entries.insert(rid.clone(), (chat.clone(), None));
            }
        }
        {
            let revealed = self.revealed.lock().unwrap();
            for rid in revealed.iter() {
                if let Some((entry, _)) = entries.get_mut(rid) {
                    translate::reveal(entry);
                }
            }
        }
        self.read_nameless(&mut entries).await;
        let mut unnamed = Vec::new();
        for (chat, _) in entries.values().filter(|(_, team)| team.is_none()) {
            self.directory.learn_last(chat);
            unnamed.extend(
                chat.get("members")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|m| str_of(m, "mri"))
                    .filter(|m| *m != self.me && !self.directory.known(m))
                    .map(str::to_owned),
            );
        }
        unnamed.sort();
        unnamed.dedup();
        for batch in unnamed.chunks(PROFILE_BATCH) {
            for row in self.service.profiles(batch).await {
                if let (Some(mri), Some(name)) = (str_of(&row, "mri"), str_of(&row, "displayName")) {
                    self.directory.remember(mri, name);
                }
            }
        }
        Ok((entries, complete))
    }

    /// Reads once the members of the untitled groups no list names anybody of,
    /// or they would be called by their thread id.
    async fn read_nameless(&self, entries: &mut HashMap<String, Entry>) {
        let unread: Vec<String> = {
            let known = self.group_people.lock().unwrap();
            entries
                .iter()
                .filter(|(rid, (chat, team))| {
                    team.is_none() && translate::nameless(chat) && !known.contains_key(rid.as_str())
                })
                .map(|(rid, _)| rid.clone())
                .take(NAMELESS_READ)
                .collect()
        };
        for batch in unread.chunks(NAMELESS_AT_ONCE) {
            futures_util::future::join_all(batch.iter().map(|rid| self.read_group_people(rid))).await;
        }
        let known = self.group_people.lock().unwrap();
        for (rid, (chat, _)) in
            entries.iter_mut().filter(|(_, (chat, team))| team.is_none() && translate::nameless(chat))
        {
            if let Some(members) = known.get(rid).filter(|members| !members.is_empty()) {
                chat["members"] = Value::Array(members.clone());
            }
        }
    }

    async fn read_group_people(&self, rid: &str) {
        let members = match self.service.roster(rid).await {
            Ok(roster) => {
                let rows = roster.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
                rows.iter().filter_map(|m| str_of(m, "id")).map(|mri| serde_json::json!({ "mri": mri })).collect()
            }
            Err(e) if matches!(e.status, 403 | 404) => Vec::new(),
            Err(_) => return,
        };
        self.group_people.lock().unwrap().insert(rid.to_owned(), members);
    }

    /// Every chat and channel with its read state and last message.
    pub async fn catch_up_global(&self) -> Result<(), RestError> {
        let (mut entries, complete) = self.listing().await?;
        {
            let held = self.entries.lock().unwrap();
            for (rid, (entry, _)) in entries.iter_mut() {
                if let Some((before, _)) = held.get(rid) {
                    *entry = translate::keep_newer_last(before, std::mem::take(entry));
                }
            }
            if !complete {
                for (rid, entry) in held.iter() {
                    entries.entry(rid.clone()).or_insert_with(|| entry.clone());
                }
            }
        }
        if !self.named_stored.swap(true, Ordering::SeqCst) {
            self.name_stored_people().await;
        }
        let rows: Vec<_> = entries.values().filter_map(|(entry, team)| self.row(entry, team.as_ref())).collect();
        *self.entries.lock().unwrap() = entries;
        self.store.write(|w| {
            for (room, sub) in &rows {
                w.upsert_room(room);
                w.upsert_subscription(sub);
            }
        });
        Ok(())
    }

    fn row(
        &self,
        entry: &Value,
        team: Option<&(String, String)>,
    ) -> Option<(crate::normalize::Room, crate::normalize::Subscription)> {
        let now = chrono::Utc::now().timestamp_millis();
        let room = match team {
            Some((_, name)) => translate::channel_room(entry, Some(name), &self.directory)?,
            None => translate::chat_room(&self.me, entry, &self.directory)?,
        };
        let team = team.map(|(id, name)| (id.as_str(), name.as_str()));
        let mut sub = translate::subscription(&room.rid, entry, &self.me, now, team);
        if let Some(seen) = sub.last_seen.filter(|_| sub.unread > 0) {
            sub.unread = self.store.unread_after(&room.rid, seen, &self.me).max(1);
        }
        Some((room, sub))
    }

    /// The room's entry updated with a newly arrived message, for its row.
    fn with_last(&self, rid: &str, resource: &Value, mine: bool) -> Option<Entry> {
        let mut entries = self.entries.lock().unwrap();
        let (entry, team) = entries.get_mut(rid)?;
        if translate::last_id(entry) > translate::int_of(resource, "id") {
            return None;
        }
        entry["lastMessage"] = serde_json::json!({
            "messageType": resource.get("messagetype"), "content": resource.get("content"),
            "from": resource.get("from"), "imDisplayName": resource.get("imdisplayname"),
            "composeTime": resource.get("composetime").or(resource.get("originalarrivaltime")),
            "id": resource.get("id"), "subject": translate::subject(resource),
        });
        for key in ["isRead", "isMessageRead", "isLastMessageFromMe"] {
            entry[key] = Value::Bool(mine);
        }
        Some((entry.clone(), team.clone()))
    }

    /// Whether a message is the one its room's entry previews.
    fn is_preview(&self, rid: &str, resource: &Value) -> bool {
        let entries = self.entries.lock().unwrap();
        let shown =
            entries.get(rid).and_then(|(entry, _)| entry.get("lastMessage")).and_then(|l| translate::int_of(l, "id"));
        shown.is_some() && shown == translate::int_of(resource, "id")
    }

    /// The room's entry previewing `resource` instead (an empty text for none), at the time it showed.
    fn with_preview(&self, rid: &str, resource: Option<&Value>) -> Option<Entry> {
        let mut entries = self.entries.lock().unwrap();
        let (entry, team) = entries.get_mut(rid)?;
        let at = entry.pointer("/lastMessage/composeTime").cloned().unwrap_or(Value::Null);
        entry["lastMessage"] = match resource {
            Some(r) => serde_json::json!({
                "messageType": r.get("messagetype"), "content": r.get("content"),
                "from": r.get("from"), "imDisplayName": r.get("imdisplayname"),
                "composeTime": at, "id": r.get("id"), "subject": translate::subject(r),
            }),
            None => serde_json::json!({ "messageType": "Text", "content": "", "composeTime": at }),
        };
        Some((entry.clone(), team.clone()))
    }

    /// The room's preview after its message was deleted: the newest message left in the room itself.
    async fn preview_after_delete(&self, rid: &str) -> Option<Entry> {
        let query = format!("view={VIEW}&pageSize={PREVIEW_LOOKBACK}");
        let (messages, _) = self.service.messages(rid, &query).await.ok()?;
        let next = messages.iter().find(|m| {
            !translate::deleted(m)
                && matches!(str_of(m, "messagetype"), Some("Text" | "RichText/Html" | "RichText"))
                && translate::message(rid, m, &self.directory).is_some_and(|x| x.thread_id.is_none())
        });
        self.with_preview(rid, next)
    }

    /// A pushed chat event into the store; a new message from someone else
    /// is answered, for a notification.
    pub async fn apply_event(&self, name: &str, resource: &Value) -> Option<Message> {
        let rid = translate::conversation_of(resource)?;
        let known = self.entries.lock().unwrap().contains_key(&rid);
        match name {
            "NewMessage" | "MessageUpdate" => {}
            "ConversationUpdate" | "ThreadUpdate" => {
                if !known {
                    let _ = self.catch_up_global().await;
                    if !self.entries.lock().unwrap().contains_key(&rid) {
                        self.adopt(&rid, &Value::Null).await;
                    }
                } else {
                    self.follow_conversation(name, &rid, resource).await;
                }
                return None;
            }
            _ => return None,
        }
        if translate::deleted(resource) {
            if let Some(id) = str_of(resource, "id") {
                self.store.write(|w| {
                    w.delete_copies(&translate::message_id(&rid, id));
                    w.recount_threads(&rid);
                });
            }
            if self.is_preview(&rid, resource)
                && let Some((entry, team)) = self.preview_after_delete(&rid).await
                && let Some((room, _)) = self.row(&entry, team.as_ref())
            {
                self.store.write(|w| w.upsert_room(&room));
            }
            return None;
        }
        if known && str_of(resource, "messagetype") == Some("ThreadActivity/TopicUpdate") {
            self.reread_conversation(&rid).await;
        }
        self.prepare(&rid, std::slice::from_ref(resource)).await;
        let message = translate::message(&rid, resource, &self.directory)?;
        let fresh = name == "NewMessage" && !self.store.has_message(&message.id);
        let mine = message.author_id == self.me;
        if !known {
            let _ = self.catch_up_global().await;
            if !self.entries.lock().unwrap().contains_key(&rid) {
                self.adopt(&rid, resource).await;
            }
        }
        if fresh && known {
            self.fill_before(&rid, resource).await;
        }
        let updated = (fresh && message.thread_id.is_none()).then(|| self.with_last(&rid, resource, mine)).flatten();
        let edited = (!fresh && self.is_preview(&rid, resource))
            .then(|| self.with_preview(&rid, Some(resource)))
            .flatten()
            .and_then(|(entry, team)| self.row(&entry, team.as_ref()));
        let followed_reply = fresh
            && !mine
            && translate::is_channel(&rid)
            && message.thread_id.as_deref().is_some_and(|root| self.store.took_part(root, &self.me));
        self.store.write(|w| {
            self.store_page(w, &rid, std::slice::from_ref(resource));
            w.recount_threads(&rid);
            if let Some(root) = message.thread_id.as_deref().filter(|_| fresh) {
                if mine {
                    w.thread_seen(&rid, root, message.ts);
                } else {
                    w.thread_reply_arrived(&rid, root, message.ts);
                }
            }
            if followed_reply {
                w.set_unread_mark(&rid, true);
            }
            if let Some((room, _)) = &edited {
                w.upsert_room(room);
            }
        });
        if let Some((room, sub)) = updated.and_then(|(entry, team)| self.row(&entry, team.as_ref())) {
            self.store.write(|w| {
                w.upsert_room(&room);
                w.upsert_subscription(&sub);
            });
        }
        if fresh && !mine && self.reads_followed(&rid) {
            self.refresh_read_positions(&rid).await;
        }
        (fresh && !mine).then_some(message)
    }

    /// Reads what a room missed before a pushed message is stored on top of
    /// it: with that message held, the hole would no longer show.
    async fn fill_before(&self, rid: &str, resource: &Value) {
        let Some(held) = self.newest_stored(rid) else { return };
        let listed = self.entries.lock().unwrap().get(rid).and_then(|(entry, _)| translate::last_id(entry));
        let Some(listed) = listed.filter(|last| *last > held && Some(*last) < translate::int_of(resource, "id")) else {
            return;
        };
        if self.filled.lock().unwrap().insert(rid.to_owned(), listed) != Some(listed) {
            let _ = self.fill_room(rid).await;
        }
    }

    /// A known room's change: what its push says, read again when it only
    /// names the thread.
    async fn follow_conversation(&self, name: &str, rid: &str, resource: &Value) {
        if name == "ThreadUpdate" {
            self.reread_conversation(rid).await;
        } else {
            self.apply_state(rid, resource);
        }
        if self.reads_followed(rid) {
            self.refresh_read_positions(rid).await;
        }
    }

    async fn reread_conversation(&self, rid: &str) {
        if let Some(conversation) = self.service.conversation(rid).await {
            self.apply_state(rid, &conversation);
        }
    }

    /// The chat service's copy of a room into its entry and its row.
    fn apply_state(&self, rid: &str, conversation: &Value) {
        let changed = self.entries.lock().unwrap().get_mut(rid).and_then(|(entry, team)| {
            translate::apply_state(entry, conversation).then(|| (entry.clone(), team.clone()))
        });
        if let Some((room, sub)) = changed.and_then(|(entry, team)| self.row(&entry, team.as_ref())) {
            *self.listed.lock().unwrap() = None;
            self.store.write(|w| {
                w.upsert_room(&room);
                w.upsert_subscription(&sub);
            });
        }
    }

    /// Whether a room's read positions were read: a room opened here.
    fn reads_followed(&self, rid: &str) -> bool {
        self.read_positions.lock().unwrap().contains_key(rid)
    }

    /// A chat a live event names that neither the snapshot nor the chat
    /// service's list (read at most every `LISTED_FOR`) holds yet, someone new
    /// writing first: read on its own and listed at once, kept until the lists
    /// catch up. `resource` stands in for its last message when it has none.
    async fn adopt(&self, rid: &str, resource: &Value) {
        let Some(mut conversation) = self.service.conversation(rid).await else { return };
        if conversation.get("lastMessage").and_then(|l| l.get("id")).is_none() && resource.is_object() {
            conversation["lastMessage"] = resource.clone();
        }
        let Some(mut chat) = translate::listed_chat(&conversation) else { return };
        if translate::nameless(&chat) {
            self.read_group_people(rid).await;
            if let Some(members) = self.group_people.lock().unwrap().get(rid) {
                chat["members"] = Value::Array(members.clone());
            }
        }
        self.directory.learn_last(&chat);
        let unnamed: Vec<String> = chat
            .get("members")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|m| str_of(m, "mri"))
            .filter(|m| *m != self.me && !self.directory.known(m))
            .map(str::to_owned)
            .collect();
        for row in self.service.profiles(&unnamed).await {
            if let (Some(mri), Some(name)) = (str_of(&row, "mri"), str_of(&row, "displayName")) {
                self.directory.remember(mri, name);
            }
        }
        let row = self.row(&chat, None);
        self.entries.lock().unwrap().insert(rid.to_owned(), (chat.clone(), None));
        self.pending.lock().unwrap().insert(rid.to_owned(), chat);
        if let Some((room, sub)) = row {
            self.store.write(|w| {
                w.upsert_room(&room);
                w.upsert_subscription(&sub);
            });
        }
    }

    /// Forgets the rooms the list no longer has; a room the last catch-up or
    /// a live message filed stays, the snapshot lagging behind a new chat. A
    /// list refused or cut proves no room gone.
    pub async fn reconcile_rooms(&self) -> Result<(), RestError> {
        let before = self.store.room_snapshot();
        let (listed, complete) = self.listing().await?;
        if !complete {
            return Ok(());
        }
        let mut live: Vec<String> = listed.into_keys().collect();
        if live.is_empty() {
            return Ok(());
        }
        live.extend(self.entries.lock().unwrap().keys().cloned());
        self.older.lock().unwrap().retain(|rid, _| !before.contains(rid) || live.contains(rid));
        self.store.write(|w| w.purge_rooms_except(&before, &live));
        Ok(())
    }

    /// People of the tenant matching `query`, for a new conversation, each
    /// handled by their sign-in name (their MRI when they show none).
    pub async fn spotlight(&self, query: &str) -> Result<Vec<crate::rooms::Found>, RestError> {
        if let Some(id) = translate::meeting_thread(query) {
            if let Some(join) = rv_teams::calling::invitation(query) {
                self.invitations.lock().unwrap().insert(id.clone(), join);
            }
            let doc = self.meeting_roster(&id).await?;
            let name = doc
                .pointer("/properties/topic")
                .or_else(|| doc.pointer("/threadProperties/topic"))
                .and_then(Value::as_str)
                .map(rv_provider::text::decode_entities)
                .unwrap_or_else(|| id.clone());
            return Ok(vec![crate::rooms::Found::Room { id, name, kind: "p".to_owned() }]);
        }
        let results = self.service.new_chat_suggestions(query).await?;
        let groups = translate::suggested_groups(&results, &self.me);
        self.suggested_groups.lock().unwrap().extend(groups);
        let people = service::people(&results, &self.me);
        let mut found = self.found.lock().unwrap();
        Ok(people
            .into_iter()
            .map(|p| {
                self.directory.remember(&p.mri, &p.name);
                let handle = p.upn.clone().unwrap_or_else(|| p.mri.clone());
                found.insert(handle.clone(), p.mri.clone());
                crate::rooms::Found::User { id: p.mri, username: handle, name: Some(p.name) }
            })
            .collect())
    }

    /// The people `@query` can name in a room, each as the display name the
    /// composer turns into a mention: the room's members, named from their
    /// profiles, then the tenant's people search.
    pub async fn mention_people(&self, rid: &str, query: &str) -> Result<Vec<crate::completion::Person>, RestError> {
        let members = self.room_people(rid).await.unwrap_or_default();
        let unknown: Vec<String> =
            members.iter().filter(|m| !self.directory.known(m)).take(MENTION_NAMING).cloned().collect();
        self.learn_names(&unknown).await;
        let mut people: Vec<crate::completion::Person> = members
            .iter()
            .filter(|m| **m != self.me && translate::object_id(m).is_some())
            .filter_map(|m| self.directory.name(m))
            .map(|name| crate::completion::Person::named(name, None))
            .filter(|p| crate::completion::rank(query, p).is_some())
            .collect();
        if people.len() >= MENTION_ENOUGH || query.trim().is_empty() {
            return Ok(people);
        }
        let found = match self.spotlight(query).await {
            Ok(found) => found,
            Err(e) if people.is_empty() => return Err(e),
            Err(_) => Vec::new(),
        };
        people.extend(found.into_iter().filter_map(|found| match found {
            crate::rooms::Found::User { id, name: Some(name), .. } if id != self.me => {
                Some(crate::completion::Person::named(name, None))
            }
            _ => None,
        }));
        Ok(people)
    }

    async fn room_people(&self, rid: &str) -> Result<Vec<String>, RestError> {
        if let Some((at, people)) = self.rosters.lock().unwrap().get(rid)
            && at.elapsed() < ROSTER_KEPT
        {
            return Ok(people.clone());
        }
        let roster = self.service.roster(rid).await?;
        let people: Vec<String> = roster_page(&roster, &self.directory).members.into_iter().map(|m| m.id).collect();
        self.rosters.lock().unwrap().insert(rid.to_owned(), (std::time::Instant::now(), people.clone()));
        Ok(people)
    }

    pub fn invitation(&self, rid: &str) -> Option<rv_teams::calling::MeetingJoin> {
        self.invitations.lock().unwrap().get(rid).cloned()
    }

    pub async fn meeting_roster(&self, rid: &str) -> Result<Value, RestError> {
        match self.service.roster(rid).await {
            Err(error) if matches!(error.status, 403 | 404) && self.invitation(rid).is_some() => Ok(Value::Null),
            other => other,
        }
    }

    pub async fn open_meeting(&self, rid: &str) -> Result<(), RestError> {
        if !rid.starts_with("19:meeting_") || !rid.ends_with("@thread.v2") {
            return Err(RestError::incomplete("Expected a Teams meeting thread"));
        }
        let doc = self.meeting_roster(rid).await?;
        let props = doc.get("properties").or_else(|| doc.get("threadProperties"));
        let mut chat = translate::listed_chat(&serde_json::json!({"id":rid,"threadProperties":props}))
            .ok_or_else(|| RestError::incomplete("Invalid meeting"))?;
        if let Some((existing, _)) = self.entries.lock().unwrap().get(rid) {
            chat = existing.clone();
        }
        translate::reveal(&mut chat);
        let (room, sub) = self.row(&chat, None).ok_or_else(|| RestError::incomplete("Invalid meeting"))?;
        self.revealed.lock().unwrap().insert(rid.to_owned());
        self.entries.lock().unwrap().insert(rid.to_owned(), (chat.clone(), None));
        self.pending.lock().unwrap().insert(rid.to_owned(), chat);
        self.store.write(|w| {
            w.upsert_room(&room);
            w.upsert_subscription(&sub);
        });
        Ok(())
    }

    /// The one-to-one chat with this person (an MRI, or a handle a people
    /// search gave), listed at once: its rid.
    /// A chat never written in is kept here until its first message makes
    /// Teams list it.
    pub async fn open_direct(&self, handle: &str) -> Result<String, RestError> {
        let mri = if handle.starts_with("8:") {
            handle.to_owned()
        } else {
            self.found
                .lock()
                .unwrap()
                .get(handle)
                .cloned()
                .ok_or_else(|| RestError::incomplete("direct message: unknown person"))?
        };
        let mri = mri.as_str();
        let now = chrono::Utc::now().timestamp_millis();
        let chat = translate::new_one_on_one(&self.me, mri, now)
            .ok_or_else(|| RestError::incomplete("direct message: not a person of this tenant"))?;
        let rid = str_of(&chat, "id").unwrap_or_default().to_owned();
        let known = {
            let mut entries = self.entries.lock().unwrap();
            entries.get_mut(&rid).map(|(entry, _)| {
                translate::reveal(entry);
                entry.clone()
            })
        };
        if let Some(known) = known {
            // A chat Teams hides is known but not listed, and opening it needs it listed.
            self.revealed.lock().unwrap().insert(rid.clone());
            if let Some((room, sub)) = self.row(&known, None) {
                self.store.write(|w| {
                    w.upsert_room(&room);
                    w.upsert_subscription(&sub);
                });
            }
            return Ok(rid);
        }
        if let Some((room, sub)) = self.row(&chat, None) {
            self.store.write(|w| {
                w.upsert_room(&room);
                w.upsert_subscription(&sub);
            });
        }
        self.entries.lock().unwrap().insert(rid.clone(), (chat.clone(), None));
        self.pending.lock().unwrap().insert(rid.clone(), chat);
        Ok(rid)
    }

    async fn existing_group(&self, wanted: &[String]) -> Result<Option<String>, RestError> {
        let suggested = self.suggested_groups.lock().unwrap().get(wanted).cloned();
        let mut local: Vec<_> = self
            .entries
            .lock()
            .unwrap()
            .iter()
            .filter(|(rid, (chat, team))| {
                team.is_none() && Some(*rid) != suggested.as_ref() && translate::same_group(chat, wanted)
            })
            .map(|(rid, (chat, _))| (translate::last_id(chat), rid.clone()))
            .collect();
        local.sort_unstable_by_key(|(last, _)| std::cmp::Reverse(*last));
        for rid in suggested.into_iter().chain(local.into_iter().map(|(_, rid)| rid)) {
            let roster = match self.service.roster(&rid).await {
                Ok(roster) => roster,
                Err(e) if e.status == 404 => continue,
                Err(e) => return Err(e),
            };
            if !roster["members"].is_array() {
                return Err(RestError::incomplete("group chat: missing roster"));
            }
            if translate::roster_matches(&roster, &rid, wanted) {
                return Ok(Some(rid));
            }
        }
        Ok(None)
    }

    pub async fn open_group(&self, handles: &[String]) -> Result<String, RestError> {
        let others = {
            let found = self.found.lock().unwrap();
            handles
                .iter()
                .map(|h| if h.starts_with("8:") { Some(h.clone()) } else { found.get(h).cloned() })
                .collect::<Option<Vec<String>>>()
                .ok_or_else(|| RestError::incomplete("group chat: unknown person"))?
        };
        let wanted =
            translate::group_members(std::iter::once(self.me.as_str()).chain(others.iter().map(String::as_str)))
                .ok_or_else(|| RestError::incomplete("group chat: invalid members"))?;
        let rid = match self.existing_group(&wanted).await? {
            Some(rid) => rid,
            None => self.service.create_group_chat(&others).await?,
        };
        self.suggested_groups.lock().unwrap().insert(wanted, rid.clone());
        let known = self.entries.lock().unwrap().get(&rid).map(|(chat, _)| chat.clone());
        let mut chat = known
            .or_else(|| translate::new_group_chat(&rid, &self.me, &others, chrono::Utc::now().timestamp_millis()))
            .ok_or_else(|| RestError::incomplete("group chat: bad clock"))?;
        translate::reveal(&mut chat);
        self.revealed.lock().unwrap().insert(rid.clone());
        if let Some((room, sub)) = self.row(&chat, None) {
            self.store.write(|w| {
                w.upsert_room(&room);
                w.upsert_subscription(&sub);
            });
        }
        self.entries.lock().unwrap().insert(rid.clone(), (chat.clone(), None));
        self.pending.lock().unwrap().insert(rid.clone(), chat);
        Ok(rid)
    }

    /// Presence for a batch of people (UPS getpresence), best effort, and
    /// their later changes pushed, once the socket's registration is known.
    pub async fn get_presence(&self, mris: &[String]) -> Vec<(String, crate::live::Presence)> {
        let route = self.presence_route.lock().unwrap().clone();
        if let Some((uri, registration)) = route {
            self.service.subscribe_presence(&uri, &registration, mris).await;
        }
        self.service.get_presence(mris).await
    }

    /// The socket registered again: presence subscriptions now point at
    /// `{trouterUri, registration}`.
    pub fn set_presence_route(&self, registered: &Value) {
        let (Some(uri), Some(registration)) = (str_of(registered, "trouterUri"), str_of(registered, "registration"))
        else {
            return;
        };
        *self.presence_route.lock().unwrap() = Some((uri.to_owned(), registration.to_owned()));
    }

    /// Declares this connection's presence endpoint for the current
    /// registration: Available while kept online, Away otherwise. Best effort.
    pub async fn announce_endpoint(&self) {
        let route = self.presence_route.lock().unwrap().clone();
        if let Some((_, registration)) = route {
            let _ = self.service.announce_endpoint(&registration, self.keep_online.load(Ordering::SeqCst)).await;
        }
    }

    pub fn set_keep_online(&self, on: bool) {
        self.keep_online.store(on, Ordering::SeqCst);
    }

    pub fn keeps_online(&self) -> bool {
        self.keep_online.load(Ordering::SeqCst)
    }

    /// Sets my availability (UPS forceavailability).
    pub async fn set_presence(&self, availability: &str) -> Result<(), RestError> {
        self.service.set_presence(availability).await
    }

    /// The profile card for an MRI. A refused or empty call degrades to the name
    /// already learned from messages, so the card shows a name, not an MRI.
    pub async fn profile(&self, key: &str, _by_id: bool) -> Result<crate::info::Profile, RestError> {
        let mri = if key.contains(':') {
            key.to_owned()
        } else {
            self.directory.mri_of_token(key).or_else(|| self.directory.mri_for(key)).unwrap_or_else(|| key.to_owned())
        };
        let rows = self.service.profiles(std::slice::from_ref(&mri)).await;
        let row = rows
            .iter()
            .find(|r| str_of(r, "mri").is_some_and(|m| m.eq_ignore_ascii_case(&mri)))
            .or_else(|| rows.first());
        Ok(profile_fields(&mri, row, &self.directory))
    }

    /// Room information: name and kind from the store, enriched with the chat
    /// service's topic. The live conversation shape (probed 2026-10-22) carries a
    /// real `threadProperties.topic` but no description or member count; those are
    /// left for the members list. A refused call still returns the name and kind.
    pub async fn room_info(&self, rid: &str) -> Result<crate::info::RoomInfo, RestError> {
        let (shown, kind) =
            self.store.room_name(rid).ok_or_else(|| crate::rest::RestError::incomplete("room info: unknown room"))?;
        let own = self
            .entries
            .lock()
            .unwrap()
            .get(rid)
            .and_then(|(entry, team)| team.as_ref().map(|_| translate::channel_name(entry)));
        let name = own.unwrap_or(shown);
        let topic = self.service.conversation(rid).await.as_ref().and_then(service::conversation_topic);
        let members = self.members(rid).await.ok().map(|p| i64::from(p.total));
        Ok(crate::info::RoomInfo {
            id: rid.to_owned(),
            name,
            kind,
            topic,
            announcement: None,
            description: None,
            members,
            read_only: false,
            encrypted: false,
            archived: false,
            default: false,
        })
    }

    /// Messages in one room matching `text`, through Substrate search.
    pub async fn search(&self, rid: &str, text: &str) -> Result<Vec<Message>, RestError> {
        let mut hits = self.service.search(rid, text).await?;
        for hit in &mut hits {
            locate_hit(&self.store, hit);
        }
        Ok(hits)
    }

    /// Download a Teams shared file through Graph, streamed to `dest`.
    pub async fn download_file(
        &self,
        url: &str,
        dest: &std::path::Path,
        progress: impl Fn(u64) + Send,
    ) -> Result<(), RestError> {
        self.service.download_file(url, dest, progress).await
    }

    /// Where starting a call goes: a chat's call link ringing its people,
    /// else the conversation's page.
    pub async fn call_url(&self, rid: &str, tenant: &str) -> Result<String, RestError> {
        if !self.thread_call(rid)
            && let Some(url) = self.ring_url(rid).await
        {
            return Ok(url);
        }
        self.page_url(rid, tenant).await
    }

    /// The conversation's page in Teams' web app, where its running call shows
    /// a Join: a channel's needs its team's Graph group id, a chat's only the
    /// tenant.
    async fn page_url(&self, rid: &str, tenant: &str) -> Result<String, RestError> {
        let channel =
            self.entries.lock().unwrap().get(rid).and_then(|(entry, team)| {
                team.as_ref().map(|_| str_of(entry, "displayName").unwrap_or(rid).to_owned())
            });
        match channel {
            Some(name) => {
                let group = self.service.parent_team(rid, self.known_group(rid).as_deref()).await?;
                Ok(translate::channel_link(rid, &name, &group, tenant))
            }
            None => Ok(translate::chat_link(rid, tenant)),
        }
    }

    /// A chat's call link, its people named by their sign-in names (the
    /// middle tier's short profiles); None when none could be read.
    async fn ring_url(&self, rid: &str) -> Option<String> {
        let people = {
            let entries = self.entries.lock().unwrap();
            translate::call_people(self.service.me(), &entries.get(rid)?.0)
        };
        if people.is_empty() {
            return None;
        }
        let mut asked = people.clone();
        asked.push(self.service.me().to_owned());
        let rows = self.service.profiles(&asked).await;
        let upn = |mri: &str| {
            rows.iter()
                .find(|r| str_of(r, "mri").is_some_and(|m| m.eq_ignore_ascii_case(mri)))
                .and_then(|r| str_of(r, "userPrincipalName"))
                .map(str::to_owned)
        };
        let users: Vec<String> = people.iter().filter_map(|m| upn(m)).collect();
        translate::call_link(&users, upn(self.service.me()).as_deref())
    }

    /// Who a call in this chat rings and, for a group's, its thread.
    pub fn call_targets(&self, rid: &str) -> Option<(Vec<String>, Option<String>)> {
        let entries = self.entries.lock().unwrap();
        let (entry, team) = entries.get(rid)?;
        if team.is_some() {
            return None;
        }
        let people = translate::call_people(self.service.me(), entry);
        let thread = group_chat(entry).then(|| rid.to_owned());
        (!people.is_empty() || thread.is_some()).then_some((people, thread))
    }

    /// The socket's route, which a call's callbacks live under; `None` until registered.
    pub fn call_route(&self) -> Option<String> {
        let route = self.presence_route.lock().unwrap();
        let (uri, _) = route.as_ref()?;
        uri.strip_suffix("unifiedPresenceService").map(str::to_owned)
    }

    /// The socket registered or closed: a closed one's address reaches nobody.
    pub fn set_socket(&self, up: bool) {
        if !up {
            *self.presence_route.lock().unwrap() = None;
        }
        self.socket.send_if_modified(|was| std::mem::replace(was, up) != up);
    }

    pub(crate) fn set_live(&self, live: Option<super::live::LiveHandle>) {
        *self.live.lock().unwrap() = live;
    }

    /// Has the sockets prove they still work, a call's media just cut.
    pub(crate) fn prove_sockets(&self) {
        if let Some(live) = &*self.live.lock().unwrap() {
            live.prove();
        }
    }

    /// Connects again at once, whatever the session's pause between its tries.
    pub(crate) fn reopen_sockets(&self) {
        if let Some(live) = &*self.live.lock().unwrap() {
            live.open();
        }
    }

    pub(crate) fn socket(&self) -> tokio::sync::watch::Receiver<bool> {
        self.socket.subscribe()
    }

    /// Whether a room's call is its thread's own, joined rather than rung: a
    /// channel's or a meeting chat's.
    pub fn thread_call(&self, rid: &str) -> bool {
        self.entries
            .lock()
            .unwrap()
            .get(rid)
            .is_some_and(|(entry, team)| team.is_some() || str_of(entry, "chatType") == Some("meeting"))
    }

    /// Where a call card's Join goes: a channel call's own join page, built from
    /// its start message's author as organizer; otherwise the conversation's page.
    pub async fn join_url(&self, call_id: &str, tenant: &str) -> Result<String, RestError> {
        if call_id.starts_with(crate::call_ring::TEAMS_RING_PREFIX) {
            return Err(RestError::incomplete("call: no conversation to join"));
        }
        let Some((rid, server)) = translate::split_id(call_id) else { return self.page_url(call_id, tenant).await };
        if self.team_of(rid).is_none() {
            return self.page_url(rid, tenant).await;
        }
        match self.service.call_organizer(rid, server).await? {
            Some(oid) => Ok(translate::meetup_link(rid, server, tenant, &oid)),
            None => self.page_url(rid, tenant).await,
        }
    }

    /// Whether a room is one Teams lets me rename here: a channel whose
    /// aggregator entry names its team's group and its own Substrate group, or
    /// a group chat (not a one-to-one, nor a meeting's).
    pub fn renamable(&self, rid: &str) -> bool {
        self.entries.lock().unwrap().get(rid).is_some_and(|(entry, team)| match team {
            Some(_) => str_of(entry, "groupId").is_some() && str_of(entry, "substrateGroupId").is_some(),
            None => group_chat(entry),
        })
    }

    /// Renames a channel as Teams' web app does, through its templates
    /// service addressed by the team's Graph group and the channel's Substrate
    /// group; a group chat through its topic.
    pub async fn rename(&self, rid: &str, name: &str, tenant: &str) -> Result<(), RestError> {
        let target = self.entries.lock().unwrap().get(rid).map(|(entry, team)| match team {
            Some(_) => str_of(entry, "groupId")
                .zip(str_of(entry, "substrateGroupId"))
                .map(|(g, o)| (Some((g.to_owned(), o.to_owned())), false)),
            None => group_chat(entry).then_some((None, true)),
        });
        match target.flatten() {
            Some((Some((group, oid)), _)) => {
                self.service.rename(&group, &oid, tenant, name).await?;
                if let Some((entry, _)) = self.entries.lock().unwrap().get_mut(rid) {
                    entry["displayName"] = Value::from(name);
                }
            }
            Some((None, true)) => {
                self.service.set_topic(rid, name).await?;
                if let Some((entry, _)) = self.entries.lock().unwrap().get_mut(rid) {
                    entry["title"] = Value::from(name);
                }
                let row = self.entries.lock().unwrap().get(rid).and_then(|(entry, _)| self.row(entry, None));
                if let Some((room, sub)) = row {
                    self.store.write(|w| {
                        w.upsert_room(&room);
                        w.upsert_subscription(&sub);
                    });
                }
            }
            _ => return Err(crate::teams::auth::refusal("teams_team_not_found", 0)),
        }
        Ok(())
    }

    /// Uploads `bytes` into a room's files folder, answering the stored file's
    /// item id, which `file_ref` shares and describes.
    pub async fn upload_file(&self, rid: &str, name: &str, mime: &str, bytes: &[u8]) -> Result<String, RestError> {
        let (channel, group) = self.files_home(rid);
        let home = if channel { FilesHome::Channel { group: group.as_deref() } } else { FilesHome::Chat };
        self.service.upload_file(rid, &home, name, mime, bytes).await
    }

    /// The stored file's message fields, re-read for its SharePoint ids.
    pub async fn file_ref(&self, rid: &str, item_id: &str) -> Result<FileRef, RestError> {
        let (channel, group) = self.files_home(rid);
        let home = if channel { FilesHome::Channel { group: group.as_deref() } } else { FilesHome::Chat };
        self.service.file_ref(rid, &home, item_id).await
    }

    /// The room's roster, from the threads service (`GET /v1/threads/<rid>`);
    /// each member is `{id: <mri>, role}`. Read-only: Teams gives no add, remove
    /// or role-change route here, so no rights travel with it.
    pub async fn members(&self, rid: &str) -> Result<crate::members::MemberPage, RestError> {
        Ok(roster_page(&self.service.roster(rid).await?, &self.directory))
    }

    pub async fn load_thread(&self, root_id: &str) -> Result<(), RestError> {
        let Some((rid, server)) = split_id(root_id) else { return Ok(()) };
        if let Some(root) = self.fetch_message(root_id).await? {
            self.store.write(|w| w.upsert_message(&root));
        }
        let target = format!("{rid};messageid={server}");
        let mut url = self
            .service
            .conversation_url(&target, &["messages"], &format!("view={VIEW}&pageSize={HISTORY_PAGE}"))
            .await?;
        let mut newest = None;
        for page in 0..THREAD_PAGES {
            let (rows, link) = match self.service.page(url).await {
                Ok(answer) => answer,
                Err(e) if page == 0 => return Err(e),
                Err(_) => break,
            };
            self.prepare(rid, &rows).await;
            let known = rows.iter().all(|m| self.holds(rid, m));
            newest = newest.max(self.ingest(rid, &rows).iter().map(|m| m.ts).max());
            let next = match link {
                Some(link) if !rows.is_empty() && !(known && page > 0) => self.service.trusted(&link).await,
                _ => None,
            };
            let Some(next) = next else { break };
            url = next;
        }
        if let Some(ts) = newest {
            self.store.write(|w| w.thread_seen(rid, root_id, ts));
        }
        Ok(())
    }

    /// A room's pinned messages among its newest `PINNED_LOOKBACK`, newest
    /// first: Teams has no list of them, its web app filters the messages it
    /// holds on `properties.pinned` (seen in a capture, 2026-10-23).
    pub async fn pinned(&self, rid: &str) -> Result<Vec<String>, RestError> {
        let (rows, _older) = self.service.messages(rid, &format!("view={VIEW}&pageSize={PINNED_LOOKBACK}")).await?;
        self.prepare(rid, &rows).await;
        let mut pinned: Vec<Message> = self.ingest(rid, &rows).into_iter().filter(|m| m.pinned).collect();
        pinned.sort_by_key(|m| std::cmp::Reverse(m.ts));
        Ok(pinned.into_iter().map(|m| m.id).collect())
    }

    /// Learns what a page's messages do not tell each on its own: the people
    /// they name, and the start of each call they end, among the stored ones
    /// too.
    async fn prepare(&self, rid: &str, raw: &[Value]) {
        self.directory.learn_calls(raw);
        for m in raw {
            if let Some(call) = self.directory.startless_call(m)
                && let Some(at) = translate::int_of(m, "id")
                && let Some(start) = self.store.running_call(rid, at)
                && let Some((_, start)) = split_id(&start)
            {
                self.directory.call_started(&call, start);
            }
        }
        self.name_people(raw).await;
    }

    /// Names the people a page mentions that the directory does not know yet
    /// (reactors above all), so the page is stored with names, not ids.
    async fn name_people(&self, raw: &[Value]) {
        let unknown = translate::unknown_people(raw, &self.directory, &self.me);
        self.learn_names(&unknown).await;
    }

    /// Names, once a session, the people rows stored earlier still show by id
    /// (before their profile was read, or by an older version).
    async fn name_stored_people(&self) {
        let unnamed: Vec<String> = self.store.unnamed_people().into_iter().filter(|mri| *mri != self.me).collect();
        let (known, unknown): (Vec<String>, Vec<String>) =
            unnamed.into_iter().partition(|mri| self.directory.known(mri));
        self.store.write(|w| {
            for mri in &known {
                w.rename_person(mri, &self.directory.shown(mri));
            }
        });
        self.learn_names(&unknown).await;
    }

    /// Reads these people's profiles and writes their names into the rows
    /// that show them by id.
    async fn learn_names(&self, mris: &[String]) {
        for batch in mris.chunks(PROFILE_BATCH) {
            let mut named = Vec::new();
            for row in self.service.profiles(batch).await {
                if let (Some(mri), Some(name)) = (str_of(&row, "mri"), str_of(&row, "displayName")) {
                    self.directory.remember(mri, name);
                    named.push((mri.to_owned(), name.to_owned()));
                }
            }
            if !named.is_empty() {
                self.store.write(|w| named.iter().for_each(|(mri, name)| w.rename_person(mri, name)));
            }
        }
    }

    fn ingest(&self, rid: &str, raw: &[Value]) -> Vec<Message> {
        let mut rows = Vec::new();
        self.store.write(|w| {
            rows = self.store_page(w, rid, raw);
            w.recount_threads(rid);
        });
        rows
    }

    /// Stores messages as the service holds them and answers those shown. Mine
    /// carry the client id they were sent with: it ends the send still waiting
    /// here, and tells a send Teams took several times, shown once.
    fn store_page(&self, w: &mut crate::store::Writer, rid: &str, raw: &[Value]) -> Vec<Message> {
        let mut delivered = std::collections::HashSet::new();
        let mut gone = Vec::new();
        let mut rows = Vec::new();
        for m in raw {
            let id = str_of(m, "id").map(|id| translate::message_id(rid, id));
            let mine = str_of(m, "from").is_some_and(|from| translate::mri_of(from) == self.me);
            let client_id = str_of(m, "clientmessageid").filter(|c| mine && !c.is_empty());
            let shown = match (&id, client_id) {
                (Some(id), Some(client_id)) => {
                    delivered.insert(client_id.to_owned());
                    w.first_copy(rid, client_id, id)
                }
                _ => true,
            };
            if translate::deleted(m) {
                gone.extend(id);
            }
            if let Some(message) = translate::message(rid, m, &self.directory).filter(|_| shown) {
                w.upsert_message(&message);
                rows.push(message);
            }
        }
        gone.iter().for_each(|id| w.delete_copies(id));
        if !delivered.is_empty() {
            w.settle_outbox(rid, &delivered, rv_teams::service::client_message_id);
        }
        rows
    }

    /// Whether the store holds this message already.
    fn holds(&self, rid: &str, raw: &Value) -> bool {
        str_of(raw, "id").is_some_and(|id| self.store.has_message(&translate::message_id(rid, id)))
    }

    /// The newest page, or the next one before those read. Teams may list by
    /// last change, an old message edited since among the newest: how far a
    /// page reaches is then its oldest change, never its smallest id.
    pub async fn load_history(&self, rid: &str, latest: Option<i64>) -> Result<HistoryPage, RestError> {
        let newest =
            self.service.conversation_url(rid, &["messages"], &format!("view={VIEW}&pageSize={HISTORY_PAGE}")).await?;
        if latest.is_none() {
            let (messages, link) = self.service.page(newest).await?;
            self.prepare(rid, &messages).await;
            let rows = self.store_newest(rid, &messages, link.clone());
            return Ok(HistoryPage {
                count: messages.len(),
                oldest_ts: reached_ts(&messages, &rows),
                more: Some(link.is_some()),
            });
        }
        let kept = self.older.lock().unwrap().get(rid).cloned();
        let mut url = match kept {
            Some(None) => return Ok(HistoryPage { count: 0, oldest_ts: None, more: Some(false) }),
            Some(Some(link)) => self.service.trusted(&link).await.unwrap_or(newest),
            None => newest,
        };
        let mut empty = 0;
        for _ in 0..OLDER_PAGES {
            let (messages, link) = self.service.page(url.clone()).await?;
            empty = if messages.is_empty() { empty + 1 } else { 0 };
            let next = match &link {
                Some(link) if empty < EMPTY_PAGES => self.service.trusted(link).await.filter(|next| *next != url),
                _ => None,
            };
            self.older.lock().unwrap().insert(rid.to_owned(), link.filter(|_| next.is_some()));
            let held: HashSet<String> = messages
                .iter()
                .filter(|m| self.holds(rid, m))
                .filter_map(|m| str_of(m, "id"))
                .map(|id| translate::message_id(rid, id))
                .collect();
            self.prepare(rid, &messages).await;
            let rows = self.ingest(rid, &messages);
            let new = rows.iter().filter(|m| !held.contains(&m.id)).count();
            match next {
                Some(older) if new == 0 => url = older,
                next => {
                    let oldest_ts = (new > 0).then(|| reached_ts(&messages, &rows)).flatten();
                    return Ok(HistoryPage { count: new, oldest_ts, more: Some(next.is_some()) });
                }
            }
        }
        Ok(HistoryPage { count: 0, oldest_ts: None, more: Some(true) })
    }

    /// Stores the room's newest page. One that starts after the newest message
    /// held leaves a hole no paging would fill: it then replaces them.
    fn store_newest(&self, rid: &str, messages: &[Value], link: Option<String>) -> Vec<Message> {
        let held = self.newest_stored(rid);
        let full = messages.len() as i64 >= HISTORY_PAGE;
        let gap =
            full && held.is_some_and(|held| messages.iter().filter_map(change_of).min().is_some_and(|at| at > held));
        let mut rows = Vec::new();
        self.store.write(|w| {
            if gap {
                w.clear_room_messages(rid);
            }
            rows = self.store_page(w, rid, messages);
            w.recount_threads(rid);
        });
        let mut older = self.older.lock().unwrap();
        if gap || held.is_none() || !older.contains_key(rid) {
            older.insert(rid.to_owned(), link);
        }
        rows
    }

    fn newest_stored(&self, rid: &str) -> Option<i64> {
        let stored = self.store.messages(rid, HISTORY_PAGE);
        stored.iter().filter_map(|m| split_id(&m.id)).filter_map(|(_, id)| id.parse::<i64>().ok()).max()
    }

    /// A page of the conversation, from its newest or from an older page's
    /// link, never stored, and the link to the page before it.
    pub async fn export_page(
        &self,
        rid: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<Message>, Option<String>), RestError> {
        let url = match cursor {
            Some(link) => {
                self.service.trusted(link).await.ok_or_else(|| RestError::incomplete("export: unexpected page link"))?
            }
            None => {
                self.service
                    .conversation_url(rid, &["messages"], &format!("view={VIEW}&pageSize={HISTORY_PAGE}"))
                    .await?
            }
        };
        let (messages, link) = self.filled_page(url).await?;
        self.prepare(rid, &messages).await;
        let rows = messages
            .iter()
            .filter(|m| !translate::deleted(m))
            .filter_map(|m| translate::message(rid, m, &self.directory))
            .collect();
        Ok((rows, link))
    }

    /// The page at `url`, or the first one before it that holds something.
    async fn filled_page(&self, url: url::Url) -> Result<(Vec<Value>, Option<String>), RestError> {
        let (mut messages, mut link) = self.service.page(url).await?;
        for _ in 0..EMPTY_PAGES {
            let Some(next) = link.as_deref().filter(|_| messages.is_empty()) else { break };
            let Some(next) = self.service.trusted(next).await else { break };
            let before = link;
            (messages, link) = self.service.page(next).await?;
            link = link.filter(|link| Some(link) != before.as_ref());
        }
        Ok((messages, link))
    }

    /// See [`crate::sync::SyncEngine::range_page`]. Teams takes no date and
    /// lists by last change: the walk starts at the newest page and ends once a
    /// page reaches changes older than `since`.
    pub(crate) async fn range_page(
        &self,
        rid: &str,
        since: Option<i64>,
        until: i64,
        cursor: Option<&str>,
    ) -> Result<RangePage, RestError> {
        let query = format!("view={VIEW}&pageSize={HISTORY_PAGE}");
        let mut url = self.service.conversation_url(rid, &["messages"], &query).await?;
        if let Some(link) = cursor {
            let older = self.service.trusted(link).await.filter(|link| conversation(link) == conversation(&url));
            url = older.ok_or_else(|| RestError::incomplete("range: unexpected page link"))?;
        }
        let (messages, link) = self.filled_page(url).await?;
        self.prepare(rid, &messages).await;
        let reached = messages.iter().filter_map(change_of).min();
        let within = |m: &Message| m.ts <= until && since.is_none_or(|since| m.ts >= since);
        Ok(RangePage {
            messages: messages
                .iter()
                .filter(|m| !translate::deleted(m))
                .filter_map(|m| translate::message(rid, m, &self.directory))
                .filter(within)
                .collect(),
            threads: Vec::new(),
            reached,
            withheld: messages.is_empty() && link.is_some(),
            next: link.filter(|_| reached.is_some_and(|at| since.is_none_or(|since| at >= since))),
        })
    }

    /// Chats only: a channel's own document does not date its last message.
    pub(crate) fn quiet_since(&self) -> HashMap<String, i64> {
        let rooms = self.store.rooms().into_iter().chain(self.store.hidden_rooms());
        rooms.filter(|r| r.kind == "d" && r.last_ts > 0).map(|r| (r.rid, r.last_ts)).collect()
    }

    /// What arrived since the room's newest stored message; a full page
    /// means more came, and the newest page then replaces the stored ones it
    /// does not reach.
    pub async fn catch_up_room(&self, rid: &str) -> Result<(), RestError> {
        if self.newest_stored(rid).is_none() {
            return Ok(());
        }
        self.fill_room(rid).await?;
        self.refresh_read_positions(rid).await;
        Ok(())
    }

    async fn fill_room(&self, rid: &str) -> Result<(), RestError> {
        let Some(since) = self.newest_stored(rid) else { return Ok(()) };
        let query = format!("view={VIEW}&pageSize={HISTORY_PAGE}&startTime={since}");
        let (messages, _) = self.service.messages(rid, &query).await?;
        if (messages.len() as i64) < HISTORY_PAGE {
            self.prepare(rid, &messages).await;
            self.ingest(rid, &messages);
            return Ok(());
        }
        let query = format!("view={VIEW}&pageSize={HISTORY_PAGE}");
        let (newest, link) = self.service.messages(rid, &query).await?;
        self.prepare(rid, &newest).await;
        self.store_newest(rid, &newest, link);
        Ok(())
    }

    /// The service's copy of one message, not stored.
    pub async fn fetch_message(&self, id: &str) -> Result<Option<Message>, RestError> {
        Ok(self.service.message(id).await?.and_then(|(rid, raw)| translate::message(&rid, &raw, &self.directory)))
    }

    /// Stores one message the live feed or a send answered with.
    pub fn ingest_one(&self, rid: &str, raw: &Value) -> Option<Message> {
        self.ingest(rid, std::slice::from_ref(raw)).into_iter().next()
    }
}

/// The conversation a chat service address names, unescaped.
fn conversation(url: &url::Url) -> Option<String> {
    let segment = url.path_segments()?.skip_while(|s| *s != "conversations").nth(1)?;
    Some(url::form_urlencoded::parse(format!("c={}", segment.replace('+', "%2B")).as_bytes()).next()?.1.into_owned())
}

/// When a message last changed: its version, else its id.
fn change_of(raw: &Value) -> Option<i64> {
    translate::int_of(raw, "version").into_iter().chain(translate::int_of(raw, "id")).max()
}

/// How far back a page reaches among the rows it showed: an old message listed
/// for its edit lies before its page and does not count.
fn reached_ts(page: &[Value], rows: &[Message]) -> Option<i64> {
    let floor = page.iter().filter_map(change_of).min();
    let in_place =
        |m: &&Message| split_id(&m.id).and_then(|(_, id)| id.parse::<i64>().ok()).is_none_or(|id| Some(id) >= floor);
    rows.iter().filter(in_place).map(|m| m.ts).min().or_else(|| rows.iter().map(|m| m.ts).min())
}

/// A short profile row as the card's fields, degrading to the directory name.
fn profile_fields(mri: &str, row: Option<&Value>, directory: &Directory) -> crate::info::Profile {
    let name = row.and_then(|r| str_of(r, "displayName")).map(str::to_owned).or_else(|| directory.name(mri));
    if let Some(name) = &name {
        directory.remember(mri, name);
    }
    let username = row
        .and_then(|r| str_of(r, "userPrincipalName").or_else(|| str_of(r, "email")))
        .map(str::to_owned)
        .unwrap_or_else(|| mri.to_owned());
    let bio = row.and_then(|r| str_of(r, "jobTitle")).filter(|t| !t.is_empty()).map(str::to_owned);
    crate::info::Profile {
        id: mri.to_owned(),
        username,
        name,
        presence: None,
        status_text: None,
        roles: Vec::new(),
        utc_offset: None,
        bio,
        avatar_etag: None,
        bot: mri.starts_with("28:"),
        bot_owner: None,
    }
}

/// A threads-service roster as a member page: each row is `{id: <mri>, role}`,
/// the name resolved from the directory when known.
fn roster_page(body: &Value, directory: &Directory) -> crate::members::MemberPage {
    let members: Vec<crate::members::Member> = body
        .get("members")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|m| {
            let mri = str_of(m, "id")?.to_owned();
            let name = directory.name(&mri);
            Some(crate::members::Member {
                id: mri.clone(),
                username: name.clone().unwrap_or(mri),
                name,
                presence: None,
                avatar_etag: None,
                roles: str_of(m, "role").map(|r| vec![r.to_owned()]).unwrap_or_default(),
            })
        })
        .collect();
    let total = members.len() as u32;
    crate::members::MemberPage { members, total }
}

/// A chat of several people: neither a one-to-one nor a meeting's chat.
fn group_chat(entry: &Value) -> bool {
    str_of(entry, "id").is_some_and(|id| id.ends_with("@thread.v2"))
        && entry.get("isOneOnOne").and_then(Value::as_bool) != Some(true)
        && str_of(entry, "chatType") != Some("meeting")
}

fn notes_of(text: rv_teams::notes::Text) -> crate::notes::Notes {
    crate::notes::Notes {
        markdown: text.markdown,
        revision: text.sequence.to_string(),
        editable: true,
        updated_by: text.updated_by,
        updated_at: text.updated_at.and_then(chrono::DateTime::from_timestamp_millis).map(|at| at.to_rfc3339()),
    }
}

fn locate_hit(store: &Store, hit: &mut Message) {
    let Some(text) = hit.text.as_deref().map(str::trim).filter(|s| !s.is_empty()) else { return };
    let until = if hit.ts % 1000 == 0 { hit.ts.saturating_add(999) } else { hit.ts };
    let rows = store.messages_between(&hit.rid, hit.ts, until);
    let mut candidates = rows.iter().filter(|row| {
        let same_author = if hit.author_id.is_empty() {
            hit.author_name.as_deref().is_some_and(|name| !name.is_empty() && row.author.as_deref() == Some(name))
        } else {
            row.author_id == hit.author_id
        };
        same_author
            && row.outbox_status.is_none()
            && row.system_type.is_none()
            && row.text.as_deref().map(str::trim) == Some(text)
    });
    if let Some(row) = candidates.next()
        && candidates.next().is_none()
    {
        hit.id.clone_from(&row.id);
        hit.thread_id.clone_from(&row.thread_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_requires_one_delivered_match_in_the_right_room_by_the_right_sender() {
        let store = Store::in_memory().unwrap();
        let hit = Message {
            id: "r/search:x".into(),
            rid: "r".into(),
            ts: 1000,
            author_id: "u".into(),
            text: Some("found".into()),
            ..Default::default()
        };
        let row = Message { id: "r/1".into(), thread_id: Some("root".into()), ts: 1234, ..hit.clone() };
        store.write(|w| {
            w.upsert_message(&Message { id: "other/1".into(), rid: "other".into(), ..row.clone() });
            w.upsert_message(&Message { id: "r/2".into(), author_id: "v".into(), ..row.clone() });
            w.upsert_message(&Message { id: "r/3".into(), text: Some("found more".into()), ..row.clone() });
        });
        let located = || {
            let mut result = hit.clone();
            locate_hit(&store, &mut result);
            result
        };
        assert_eq!(located().id, hit.id);
        store.write(|w| w.upsert_message(&row));
        assert_eq!(located().id, row.id);
        assert_eq!(located().thread_id, row.thread_id);
        store.write(|w| w.upsert_message(&Message { id: "r/4".into(), ts: 1345, ..row.clone() }));
        assert_eq!(located().id, hit.id);
        let mut exact = Message { ts: 1234, ..hit.clone() };
        locate_hit(&store, &mut exact);
        assert_eq!(exact.id, row.id);
    }

    #[test]
    fn a_short_profile_becomes_the_card_and_degrades_to_the_learned_name() {
        let dir = Directory::default();
        let mri = "8:orgid:aaaa";
        dir.remember(mri, "Known Name");
        let row = serde_json::json!({ "mri": mri, "displayName": "Ada Lovelace", "userPrincipalName": "ada@contoso.com", "jobTitle": "Engineer" });
        let full = profile_fields(mri, Some(&row), &dir);
        assert_eq!(full.id, mri);
        assert_eq!(full.username, "ada@contoso.com");
        assert_eq!(full.name.as_deref(), Some("Ada Lovelace"));
        assert_eq!(full.bio.as_deref(), Some("Engineer"));
        assert!(!full.bot);
        let degraded = profile_fields(mri, None, &dir);
        assert_eq!(degraded.name.as_deref(), Some("Ada Lovelace"));
        assert_eq!(degraded.username, mri);
        assert!(degraded.bio.is_none());
        let bot = profile_fields("28:orgid:app", Some(&serde_json::json!({ "displayName": "Helper" })), &dir);
        assert!(bot.bot);
    }

    #[test]
    fn a_display_name_resolves_to_its_mri_only_when_unambiguous() {
        let dir = Directory::default();
        dir.remember("8:one", "Alice");
        assert_eq!(dir.mri_for("Alice").as_deref(), Some("8:one"));
        dir.remember("8:two", "Alice");
        assert!(dir.mri_for("Alice").is_none());
        assert!(dir.mri_for("Nobody").is_none());
    }

    #[test]
    fn roster_page_maps_members_and_resolves_names() {
        let dir = Directory::default();
        dir.remember("8:orgid:aaaa", "Ada Lovelace");
        let body = serde_json::json!({ "members": [
            { "id": "8:orgid:aaaa", "role": "Admin" },
            { "id": "8:orgid:bbbb", "role": "User" },
        ] });
        let page = roster_page(&body, &dir);
        assert_eq!(page.total, 2);
        assert_eq!(page.members[0].id, "8:orgid:aaaa");
        assert_eq!(page.members[0].username, "Ada Lovelace");
        assert_eq!(page.members[0].roles, vec!["Admin".to_owned()]);
        assert_eq!(page.members[1].username, "8:orgid:bbbb");
        assert_eq!(roster_page(&serde_json::json!({}), &dir).total, 0);
    }
}
