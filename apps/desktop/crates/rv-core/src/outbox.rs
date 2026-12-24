//! The message `_id` is generated client-side before anything is shown. The
//! message appears at once (optimistic row, `updated_at = 0`), the outbox
//! persists the intent, and a replay after a crash never duplicates it.
//!
//! In an encrypted room the text is encrypted when it leaves, never before;
//! without the room's key (locked) the row waits instead of failing.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CLOCK_SKEW_MS: i64 = 120_000;
const DELIVERY_UNCERTAIN: &str = "Delivery could not be confirmed. Check the conversation before retrying.";

use serde_json::{Value, json};

use crate::mattermost::sync::MmSync;
use crate::normalize::Message;
use crate::rest::{CallOptions, RestClient, RestError};
use crate::slack::sync::SlackSync;
use crate::slack::translate::{client_msg_id, first_ts_of, markdown_to_mrkdwn, split_id};
use crate::store::Store;
use crate::sync::Backend;
use crate::sync::SyncEngine;
use crate::teams::sync::TeamsSync;
use crate::uploads::OFFLINE_RETRY;

/// 24 hex characters: the shape of Rocket.Chat `_id`s.
pub fn generate_message_id() -> String {
    (0..12).map(|_| format!("{:02x}", fastrand::u8(..))).collect()
}

type Encryptor = dyn Fn(&str, &Value) -> Option<Value> + Send + Sync;

enum Delivered {
    Yes(Value),
    No,
    Unknown,
    Ambiguous,
}

pub struct Outbox {
    store: Arc<Store>,
    rest: RestClient,
    sync: Arc<SyncEngine>,
    me_id: String,
    me_name: String,
    id_generator: Mutex<Box<dyn FnMut() -> String + Send>>,
    encryptor: Mutex<Option<Arc<Encryptor>>>,
    running: AtomicBool,
    again: AtomicBool,
    /// Mattermost rows a POST went out for in this session, answered or not.
    attempted: Mutex<HashSet<String>>,
    explicit_retries: Mutex<HashSet<String>>,
    started_at: i64,
    /// Passes in a row that stopped short of the queue's end.
    stopped_passes: AtomicU32,
    asked_to_wait: Mutex<Option<Duration>>,
    stopped: Arc<tokio::sync::Notify>,
    /// Sends of a Teams row that ended without an answer and without a trace.
    lost_sends: Mutex<HashMap<String, u32>>,
}

/// Sends of one Teams row before it is shown as failed.
const LOST_SENDS: u32 = 4;

impl Outbox {
    pub fn new(store: Arc<Store>, rest: RestClient, sync: Arc<SyncEngine>, me_id: &str, me_name: &str) -> Self {
        Outbox {
            store,
            rest,
            sync,
            me_id: me_id.to_owned(),
            me_name: me_name.to_owned(),
            id_generator: Mutex::new(Box::new(generate_message_id)),
            encryptor: Mutex::new(None),
            running: AtomicBool::new(false),
            again: AtomicBool::new(false),
            attempted: Mutex::new(HashSet::new()),
            explicit_retries: Mutex::new(HashSet::new()),
            started_at: chrono::Utc::now().timestamp_millis(),
            stopped_passes: AtomicU32::new(0),
            asked_to_wait: Mutex::default(),
            stopped: Arc::default(),
            lost_sends: Mutex::default(),
        }
    }

    /// Runs the queue again, later and later, after each pass that stopped
    /// before its end: nothing else would until the next reconnection.
    pub async fn keep_retrying(outbox: std::sync::Weak<Outbox>) {
        loop {
            let Some(stopped) = outbox.upgrade().map(|o| o.stopped.clone()) else { return };
            stopped.notified().await;
            let Some(delay) = outbox.upgrade().map(|o| o.next_pass_in()) else { return };
            tokio::time::sleep(delay).await;
            let Some(outbox) = outbox.upgrade() else { return };
            outbox.process().await;
        }
    }

    fn next_pass_in(&self) -> Duration {
        let passes = self.stopped_passes.load(Ordering::SeqCst).saturating_sub(1) as usize;
        let asked = self.asked_to_wait.lock().unwrap().take().unwrap_or_default();
        OFFLINE_RETRY[passes.min(OFFLINE_RETRY.len() - 1)].max(asked)
    }

    pub fn set_id_generator(&self, generator: impl FnMut() -> String + Send + 'static) {
        *self.id_generator.lock().unwrap() = Box::new(generator);
    }

    /// How a payload is encrypted for a room: None while it cannot be.
    pub fn set_encryptor(&self, encryptor: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static) {
        *self.encryptor.lock().unwrap() = Some(Arc::new(encryptor));
    }

    /// Shows the message at once and persists the intent. Call `process` to send.
    pub fn enqueue(&self, rid: &str, text: &str, thread_id: Option<&str>) -> String {
        self.enqueue_reply(rid, text, thread_id, false)
    }

    /// `enqueue`, a thread reply `shown` in the room too (`tshow`): it shows
    /// there at once, and the row keeps it for a replay. Rocket.Chat only.
    pub fn enqueue_reply(&self, rid: &str, text: &str, thread_id: Option<&str>, shown: bool) -> String {
        let shown = shown && thread_id.is_some();
        let id = (self.id_generator.lock().unwrap())();
        let message = Message {
            id: id.clone(),
            rid: rid.to_owned(),
            text: Some(text.to_owned()),
            ts: chrono::Utc::now().timestamp_millis(),
            author_id: self.me_id.clone(),
            author_name: Some(self.me_name.clone()),
            system_type: self.store.room_encrypted(rid).then(|| crate::normalize::ENCRYPTED_TYPE.to_owned()),
            thread_id: thread_id.map(str::to_owned),
            thread_shown: shown,
            updated_at: 0,
            ..Default::default()
        };
        self.store.write(|w| {
            w.upsert_message(&message);
            w.insert_reply(&id, rid, text, thread_id, shown);
        });
        id
    }

    /// Drops a failed send locally, the server never having taken it. False when
    /// `id` is not a failed send.
    pub fn discard(&self, id: &str) -> bool {
        let gone = self.store.write(|w| w.discard_failed_outbox(id));
        if gone {
            self.attempted.lock().unwrap().remove(id);
            self.explicit_retries.lock().unwrap().remove(id);
            self.lost_sends.lock().unwrap().remove(id);
        }
        gone
    }

    pub fn retry(&self, id: &str) {
        self.store.write(|w| w.mark_outbox_pending(id));
        self.explicit_retries.lock().unwrap().insert(id.to_owned());
    }

    /// Flushes pending rows in order. Re-entrant: a pass requested while one
    /// runs is noted and run at the end.
    pub async fn process(&self) {
        if self.running.swap(true, Ordering::SeqCst) {
            self.again.store(true, Ordering::SeqCst);
            return;
        }
        loop {
            self.again.store(false, Ordering::SeqCst);
            let reachable = self.pass().await;
            if reachable {
                self.stopped_passes.store(0, Ordering::SeqCst);
            } else {
                self.stopped_passes.fetch_add(1, Ordering::SeqCst);
                self.stopped.notify_one();
            }
            if !reachable || !self.again.load(Ordering::SeqCst) {
                break;
            }
        }
        self.running.store(false, Ordering::SeqCst);
    }

    /// Returns false when the server is out of reach: no point insisting.
    async fn pass(&self) -> bool {
        match self.sync.backend() {
            Backend::Mattermost(mm) => {
                return self.pass_mattermost(mm).await;
            }
            Backend::Slack(slack) => {
                return self.pass_slack(slack).await;
            }
            Backend::Teams(teams) => {
                return self.pass_teams(teams).await;
            }
            Backend::RocketChat => {}
        }
        for entry in self.store.pending_outbox() {
            let Some(message) = self.message_of(&entry) else { continue };
            match self.rest.post("chat.sendMessage", CallOptions::body(json!({"message": message}))).await {
                Ok(response) => {
                    self.store.write(|w| w.delete_outbox(&entry.id));
                    if let Some(doc) = response.get("message") {
                        self.sync.ingest_messages(std::slice::from_ref(doc));
                    }
                }
                // Unreachable: the row stays pending for the next trigger.
                Err(e) if e.status == 0 => return false,
                // Replaying an accepted `_id` answers 400 on 8.5, not success:
                // the answer cannot tell "already delivered" from "refused". Ask.
                Err(e) => match self.delivered(&entry.id).await {
                    // Could not ask. The next rows would burn the same quota for the same verdict.
                    Delivered::Unknown | Delivered::Ambiguous => return false,
                    Delivered::Yes(doc) => {
                        self.sync.ingest_messages(&[doc]);
                        self.store.write(|w| w.delete_outbox(&entry.id));
                    }
                    Delivered::No => self.store.write(|w| w.mark_outbox_failed(&entry.id, &e.message)),
                },
            }
        }
        true
    }

    /// The message as it leaves, or None while it waits for a room key.
    fn message_of(&self, entry: &crate::store::OutboxEntry) -> Option<Value> {
        let mut message = json!({"_id": entry.id, "rid": entry.rid});
        if let Some(tmid) = &entry.thread_id {
            message["tmid"] = json!(tmid);
            // Probed on 8.5.1: accepted beside `tmid` and echoed.
            if entry.shown {
                message["tshow"] = json!(true);
            }
        }
        if !self.store.room_encrypted(&entry.rid) {
            message["msg"] = json!(entry.text);
            return Some(message);
        }
        let encrypt = self.encryptor.lock().unwrap().clone()?;
        message["content"] = encrypt(&entry.rid, &json!({"msg": entry.text}))?;
        message["t"] = json!(crate::normalize::ENCRYPTED_TYPE);
        message["e2e"] = json!("pending");
        message["e2eMentions"] = crate::e2e::mentions(&entry.text);
        Some(message)
    }

    /// Mattermost mints the post id: the row leaves under its client id as
    /// `pending_post_id`, which the server echoes and deduplicates for a short
    /// while. Past that, a refusal is checked against my newest posts, and so is
    /// a row about to go out again when it may already have (sent once in this
    /// session with its answer lost, or queued before a restart): a blind replay
    /// would post a duplicate once the server has forgotten the id.
    async fn pass_mattermost(&self, mm: &MmSync) -> bool {
        for entry in self.store.pending_outbox() {
            let explicit = self.explicit_retries.lock().unwrap().remove(&entry.id);
            let replay =
                !explicit && (self.attempted.lock().unwrap().contains(&entry.id) || entry.created_at < self.started_at);
            if replay {
                match self.mine_on_server(&entry).await {
                    Delivered::Unknown => return false,
                    Delivered::Ambiguous => {
                        self.store.write(|w| w.mark_outbox_failed(&entry.id, DELIVERY_UNCERTAIN));
                        continue;
                    }
                    Delivered::Yes(post) => {
                        self.mm_delivered(mm, &entry.id, post);
                        continue;
                    }
                    Delivered::No => {}
                }
            }
            self.attempted.lock().unwrap().insert(entry.id.clone());
            let mut body = json!({"channel_id": entry.rid, "message": entry.text,
                "root_id": entry.thread_id.clone().unwrap_or_default(),
                "pending_post_id": crate::mattermost::pending_post_id(&self.me_id, &entry.id)});
            // kChat refuses any `props` key it does not know with 422 (probed).
            if !mm.kchat() {
                body["props"] = json!({"rocket_vibe_client_id": entry.id});
            }
            let post = match self.rest.post("posts", CallOptions::body(body)).await {
                Ok(post) => post,
                Err(e) if e.status == 0 => return false,
                // The first POST of this row is still being saved: not a refusal.
                // The row stays pending; the next pass looks for it first.
                Err(e) if e.error.as_deref() == Some(STILL_SAVING) => return false,
                Err(e) => match self.mine_on_server(&entry).await {
                    Delivered::Unknown => return false,
                    Delivered::Ambiguous => {
                        self.store.write(|w| w.mark_outbox_failed(&entry.id, DELIVERY_UNCERTAIN));
                        continue;
                    }
                    Delivered::Yes(post) => post,
                    Delivered::No => {
                        self.store.write(|w| w.mark_outbox_failed(&entry.id, &e.message));
                        continue;
                    }
                },
            };
            self.mm_delivered(mm, &entry.id, post);
        }
        true
    }

    /// Slack mints the message `ts`: the row leaves with a `client_msg_id`
    /// derived from its id, which Slack echoes on the message. Whether it also
    /// deduplicates on it is unqualified, so it only serves to look the
    /// message up: before a replay of a row that may have gone out, and after
    /// a lost answer, which otherwise fails as "delivery unknown", never replayed.
    async fn pass_slack(&self, slack: &SlackSync) -> bool {
        for entry in self.store.pending_outbox() {
            let explicit = self.explicit_retries.lock().unwrap().remove(&entry.id);
            let replay =
                !explicit && (self.attempted.lock().unwrap().contains(&entry.id) || entry.created_at < self.started_at);
            if replay {
                match self.mine_on_slack(&entry).await {
                    Delivered::Unknown => return false,
                    Delivered::Ambiguous => {
                        self.store.write(|w| w.mark_outbox_failed(&entry.id, DELIVERY_UNCERTAIN));
                        continue;
                    }
                    Delivered::Yes(message) => {
                        self.slack_delivered(slack, &entry, message).await;
                        continue;
                    }
                    Delivered::No => {}
                }
            }
            self.attempted.lock().unwrap().insert(entry.id.clone());
            let id_of = |username: &str| slack.directory.id_of(username);
            let mut params = vec![
                ("channel", entry.rid.clone()),
                ("text", markdown_to_mrkdwn(&entry.text, &id_of)),
                ("client_msg_id", client_msg_id(&entry.id)),
            ];
            if let Some((_, ts)) = entry.thread_id.as_deref().and_then(split_id) {
                params.push(("thread_ts", ts.to_owned()));
                if entry.shown {
                    params.push(("reply_broadcast", "true".to_owned()));
                }
            }
            let answered = self.rest.post("chat.postMessage", CallOptions::params(params)).await;
            let sent = match answered {
                Ok(body) => match (body.get("message"), body.get("ts").and_then(Value::as_str)) {
                    (Some(message), Some(ts)) => {
                        let mut message = message.clone();
                        message["ts"] = json!(ts);
                        Some(message)
                    }
                    _ => None,
                },
                Err(e)
                    if e.error.as_deref() == Some(crate::slack::RATE_LIMITED) || crate::rest::is_token_rejected(&e) =>
                {
                    return false;
                }
                Err(e) if e.understood && e.status < 500 => {
                    let code = e.error.as_deref().unwrap_or("refused");
                    self.store
                        .write(|w| w.mark_outbox_failed(&entry.id, &format!("Slack refused the message ({code}).")));
                    continue;
                }
                Err(_) => None,
            };
            let message = match sent {
                Some(message) => message,
                None => match self.mine_on_slack(&entry).await {
                    Delivered::Unknown => return false,
                    Delivered::Yes(message) => message,
                    Delivered::No | Delivered::Ambiguous => {
                        self.store.write(|w| w.mark_outbox_failed(&entry.id, DELIVERY_UNCERTAIN));
                        continue;
                    }
                },
            };
            self.slack_delivered(slack, &entry, message).await;
        }
        true
    }

    /// Teams mints the message id; the row leaves with a client id derived
    /// from its own, which Teams echoes and never deduplicates: posted twice,
    /// it is two messages. A lost answer, a replay of a row that may have gone
    /// out, or a retry looks for it before ever sending again.
    async fn pass_teams(&self, teams: &TeamsSync) -> bool {
        for entry in self.store.pending_outbox() {
            let explicit = self.explicit_retries.lock().unwrap().remove(&entry.id);
            let replay =
                explicit || self.attempted.lock().unwrap().contains(&entry.id) || entry.created_at < self.started_at;
            let client_id = crate::teams::actions::client_message_id(&entry.id);
            if replay {
                match self.mine_on_teams(teams, &entry, &client_id).await {
                    Delivered::Unknown => return false,
                    Delivered::Ambiguous if !explicit => {
                        self.store.write(|w| w.mark_outbox_failed(&entry.id, DELIVERY_UNCERTAIN));
                        continue;
                    }
                    Delivered::Yes(message) => {
                        self.teams_delivered(teams, &entry, &message);
                        continue;
                    }
                    Delivered::No | Delivered::Ambiguous => {}
                }
            }
            self.attempted.lock().unwrap().insert(entry.id.clone());
            let sent = teams.send(&entry.rid, entry.thread_id.as_deref(), &entry.text, &client_id).await;
            let accepted = match sent {
                Ok(id) => Some(id),
                Err(e) if e.status == 429 || e.status == 401 => {
                    *self.asked_to_wait.lock().unwrap() = e.retry_after.map(Duration::from_secs);
                    return false;
                }
                Err(e) if e.status >= 400 && e.status < 500 => {
                    self.store.write(|w| {
                        w.mark_outbox_failed(&entry.id, &format!("Teams refused the message ({}).", e.status))
                    });
                    continue;
                }
                Err(_) => None,
            };
            match (self.mine_on_teams(teams, &entry, &client_id).await, accepted) {
                (Delivered::Yes(message), _) => self.teams_delivered(teams, &entry, &message),
                (_, Some(id)) => self.teams_accepted(&entry, &id),
                (Delivered::Unknown, None) => return false,
                (Delivered::No, None) if self.may_send_again(&entry.id) => return false,
                (Delivered::No | Delivered::Ambiguous, None) => {
                    self.lost_sends.lock().unwrap().remove(&entry.id);
                    self.store.write(|w| w.mark_outbox_failed(&entry.id, DELIVERY_UNCERTAIN));
                }
            }
        }
        true
    }

    fn may_send_again(&self, id: &str) -> bool {
        let mut lost = self.lost_sends.lock().unwrap();
        let sends = lost.entry(id.to_owned()).or_default();
        *sends += 1;
        *sends < LOST_SENDS
    }

    /// Teams took the message as `id` and cannot show it yet: the row becomes
    /// that message, which Teams' own copy overwrites when it comes.
    fn teams_accepted(&self, entry: &crate::store::OutboxEntry, id: &str) {
        let message = Message {
            id: crate::teams::translate::message_id(&entry.rid, id),
            rid: entry.rid.clone(),
            text: Some(entry.text.clone()),
            ts: id.parse().unwrap_or(entry.created_at),
            author_id: self.me_id.clone(),
            author_name: Some(self.me_name.clone()),
            thread_id: entry.thread_id.clone(),
            updated_at: 1,
            ..Default::default()
        };
        self.store.write(|w| {
            w.delete_outbox(&entry.id);
            w.delete_message(&entry.id);
            w.upsert_message(&message);
        });
        self.attempted.lock().unwrap().remove(&entry.id);
        self.lost_sends.lock().unwrap().remove(&entry.id);
    }

    fn teams_delivered(&self, teams: &TeamsSync, entry: &crate::store::OutboxEntry, message: &Value) {
        self.store.write(|w| {
            w.delete_outbox(&entry.id);
            w.delete_message(&entry.id);
        });
        teams.ingest_one(&entry.rid, message);
        self.attempted.lock().unwrap().remove(&entry.id);
        self.lost_sends.lock().unwrap().remove(&entry.id);
    }

    /// Looked for since the row was queued, then in the newest page whatever
    /// its age: this device's clock may run ahead of Teams' by more than
    /// `CLOCK_SKEW_MS`. A chat Teams does not know (404) holds no message.
    async fn mine_on_teams(&self, teams: &TeamsSync, entry: &crate::store::OutboxEntry, client_id: &str) -> Delivered {
        let failed = |e: RestError| match e.status {
            404 => Delivered::No,
            _ if no_verdict(&e) => Delivered::Unknown,
            _ => Delivered::Ambiguous,
        };
        let full = match teams.mine_since(&entry.rid, entry.created_at - CLOCK_SKEW_MS, client_id).await {
            Ok((Some(message), _)) => return Delivered::Yes(message),
            Ok((None, full)) => full,
            Err(e) => return failed(e),
        };
        match teams.mine_since(&entry.rid, 0, client_id).await {
            Ok((Some(message), _)) => Delivered::Yes(message),
            Ok((None, _)) if full => Delivered::Ambiguous,
            Ok((None, _)) => Delivered::No,
            Err(e) => failed(e),
        }
    }

    async fn slack_delivered(&self, slack: &SlackSync, entry: &crate::store::OutboxEntry, message: Value) {
        self.store.write(|w| {
            w.delete_outbox(&entry.id);
            w.delete_message(&entry.id);
        });
        slack.ingest_one(&entry.rid, &message).await;
        self.attempted.lock().unwrap().remove(&entry.id);
    }

    /// Only the row's own `client_msg_id`, from me, proves a delivery. A
    /// window with more after it cannot prove absence.
    async fn mine_on_slack(&self, entry: &crate::store::OutboxEntry) -> Delivered {
        let mut params = vec![
            ("channel", entry.rid.clone()),
            ("oldest", first_ts_of((entry.created_at - CLOCK_SKEW_MS).max(0))),
            ("inclusive", "true".to_owned()),
            ("limit", "100".to_owned()),
        ];
        let method = match entry.thread_id.as_deref().and_then(split_id) {
            Some((_, ts)) => {
                params.push(("ts", ts.to_owned()));
                "conversations.replies"
            }
            None => "conversations.history",
        };
        let marker = client_msg_id(&entry.id);
        match self.rest.post(method, CallOptions::params(params)).await {
            Ok(body) => {
                let messages = body.get("messages").and_then(Value::as_array).cloned().unwrap_or_default();
                let field = |m: &Value, key: &str| m.get(key).and_then(Value::as_str).map(str::to_owned);
                if let Some(found) = messages.into_iter().find(|m| {
                    field(m, "client_msg_id").as_deref() == Some(marker.as_str())
                        && field(m, "user").as_deref() == Some(self.me_id.as_str())
                }) {
                    return Delivered::Yes(found);
                }
                if body.get("has_more").and_then(Value::as_bool) == Some(true) {
                    Delivered::Ambiguous
                } else {
                    Delivered::No
                }
            }
            Err(e)
                if unanswered(&e)
                    || e.error.as_deref() == Some(crate::slack::RATE_LIMITED)
                    || crate::rest::is_token_rejected(&e) =>
            {
                Delivered::Unknown
            }
            Err(_) => Delivered::No,
        }
    }

    fn mm_delivered(&self, mm: &MmSync, id: &str, post: Value) {
        self.store.write(|w| {
            w.delete_outbox(id);
            w.delete_message(id);
        });
        mm.ingest(&[post]);
        self.attempted.lock().unwrap().remove(id);
    }

    /// Only a durable operation marker proves delivery. Legacy text matches
    /// remain visible as failed sends, awaiting the user's explicit retry.
    async fn mine_on_server(&self, entry: &crate::store::OutboxEntry) -> Delivered {
        let options = CallOptions::params([("per_page", "30")]);
        match self.rest.get(&format!("channels/{}/posts", entry.rid), options).await {
            Ok(list) => {
                let posts = crate::mattermost::sync::ordered(&list);
                if let Some(post) = posts.iter().find(|p| {
                    p.get("user_id").and_then(Value::as_str) == Some(self.me_id.as_str())
                        && p.get("channel_id").and_then(Value::as_str) == Some(entry.rid.as_str())
                        && p.pointer("/props/rocket_vibe_client_id").and_then(Value::as_str) == Some(entry.id.as_str())
                }) {
                    return Delivered::Yes(post.clone());
                }
                // A page containing only newer posts cannot prove absence.
                if posts.len() >= 30
                    && !posts.iter().any(|p| {
                        p.get("create_at")
                            .and_then(Value::as_i64)
                            .is_some_and(|at| at < entry.created_at - CLOCK_SKEW_MS)
                    })
                {
                    return Delivered::Ambiguous;
                }
                if posts.iter().any(|p| {
                    let field = |key: &str| p.get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
                    field("user_id") == Some(self.me_id.as_str())
                        && p.pointer("/props/rocket_vibe_client_id").and_then(Value::as_str).is_none()
                        && field("message") == Some(entry.text.as_str())
                        && field("root_id") == entry.thread_id.as_deref()
                        && p.get("create_at")
                            .and_then(Value::as_i64)
                            .is_some_and(|at| at >= entry.created_at - CLOCK_SKEW_MS)
                }) {
                    Delivered::Ambiguous
                } else {
                    Delivered::No
                }
            }
            Err(e) if no_verdict(&e) => Delivered::Unknown,
            Err(_) => Delivered::No,
        }
    }

    async fn delivered(&self, id: &str) -> Delivered {
        match self.rest.get("chat.getMessage", CallOptions::params([("msgId", id)])).await {
            Ok(response) => match response.get("message") {
                Some(doc) if doc.get("_id").and_then(Value::as_str) == Some(id) => Delivered::Yes(doc.clone()),
                _ => Delivered::No,
            },
            Err(e) if no_verdict(&e) => Delivered::Unknown,
            Err(_) => Delivered::No,
        }
    }
}

/// The lookup got no verdict: silence, the rate limit (`chat.getMessage`
/// shares the 10/min of `chat.sendMessage`), or a server error, such as a proxy's
/// 502 while the server restarts. None of these says the message was refused;
/// marking it failed would turn a maintenance window into retyped messages.
/// Mattermost's answer while the first POST with the same `pending_post_id` is being saved.
const STILL_SAVING: &str = "api.post.deduplicate_create_post.pending";

fn unanswered(e: &RestError) -> bool {
    e.status == 0 || e.status == 429 || e.status >= 500
}

fn no_verdict(e: &RestError) -> bool {
    unanswered(e) || crate::rest::is_token_rejected(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_ids_look_like_rocket_chat_ids() {
        let id = generate_message_id();
        assert_eq!(id.len(), 24);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_ne!(id, generate_message_id());
    }

    #[test]
    fn a_rejected_token_gives_no_verdict() {
        let rejected = RestError { status: 401, understood: true, ..RestError::network(String::new()) };
        assert!(no_verdict(&rejected));
        let proxy = RestError { status: 401, ..RestError::network(String::new()) };
        assert!(!no_verdict(&proxy));
        assert!(!no_verdict(&RestError { status: 400, understood: true, ..RestError::network(String::new()) }));
    }
}
