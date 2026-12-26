//! Who a Slack user or bot id is, read lazily and kept for the session.
//! Messages name people by id only: every path that translates calls
//! `ensure` first with the ids of the whole page.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use serde_json::Value;

use rv_provider::rest::{CallOptions, RestClient};

const CONCURRENCY: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct User {
    pub id: String,
    pub username: String,
    pub display: Option<String>,
    pub avatar: Option<String>,
    /// The profile's status emoji as a glyph, and when it ends (seconds; 0 never).
    pub status: Option<(String, i64)>,
    pub status_text: Option<(String, i64)>,
}

impl User {
    /// `users.info`'s `user`.
    pub fn from_json(raw: &Value) -> Option<User> {
        let id = raw.get("id")?.as_str()?.to_owned();
        let username = raw.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(&id).to_owned();
        let profile = raw.get("profile").unwrap_or(&Value::Null);
        let part = |key: &str| profile.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
        let display = part("display_name").or_else(|| part("real_name")).unwrap_or(&username).to_owned();
        let avatar = part("image_72").filter(|u| u.starts_with("https://")).map(str::to_owned);
        let given = profile.pointer("/status_emoji_display_info/0/unicode").and_then(Value::as_str).map(|points| {
            points
                .split('-')
                .filter_map(|p| u32::from_str_radix(p, 16).ok().and_then(char::from_u32))
                .collect::<String>()
        });
        let until = profile.get("status_expiration").and_then(Value::as_i64).unwrap_or(0);
        let status_text = part("status_text").map(|text| (text.to_owned(), until));
        let status = given
            .filter(|g| !g.is_empty())
            .or_else(|| part("status_emoji").and_then(super::emojis::glyph_of))
            .map(|glyph| (glyph, until));
        Some(User { id, username, display: Some(display), avatar, status, status_text })
    }

    pub fn active_status(&self, now: i64) -> Option<String> {
        let (text, until) = self.status_text.as_ref()?;
        (*until <= 0 || *until > now).then(|| text.clone())
    }
}

/// A user group: its handle and who is in it.
#[derive(Debug, Clone, Default)]
struct Group {
    handle: String,
    members: HashSet<String>,
}

#[derive(Default)]
pub struct Directory {
    pub(crate) aliases: Mutex<HashMap<String, String>>,
    users: Mutex<HashMap<String, User>>,
    bots: Mutex<HashMap<String, String>>,
    /// The workspace's user groups, read when a message first names one.
    groups: Mutex<HashMap<String, Group>>,
    /// Files other organisations share, by id: a message carries only a stub of them.
    files: Mutex<HashMap<String, Value>>,
    /// Ids Slack refused to name: asked once per session.
    unknown: Mutex<HashSet<String>>,
}

impl Directory {
    pub fn reaction_code(&self, name: &str) -> String {
        let aliases = self.aliases.lock().unwrap();
        super::emojis::reaction_code(aliases.get(name).map_or(name, String::as_str))
    }

    pub fn remember(&self, user: User) {
        self.users.lock().unwrap().insert(user.id.clone(), user);
    }

    pub fn user(&self, id: &str) -> Option<User> {
        self.users.lock().unwrap().get(id).cloned()
    }

    pub fn username(&self, id: &str) -> Option<String> {
        self.users.lock().unwrap().get(id).map(|u| u.username.clone())
    }

    pub fn display_name(&self, id: &str) -> Option<String> {
        self.users.lock().unwrap().get(id).and_then(|u| u.display.clone())
    }

    pub fn id_of(&self, username: &str) -> Option<String> {
        self.users.lock().unwrap().values().find(|u| u.username == username).map(|u| u.id.clone())
    }

    /// The display name of a known username.
    pub fn name_of(&self, username: &str) -> Option<String> {
        self.users.lock().unwrap().values().find(|u| u.username == username).and_then(|u| u.display.clone())
    }

    /// Whether someone's profile was read, not just their username stored.
    fn fetched(&self, id: &str) -> bool {
        self.users.lock().unwrap().get(id).is_some_and(|u| u.display.is_some())
    }

    /// Someone's status emoji, while it lasts.
    pub fn status_emoji(&self, id: &str) -> Option<String> {
        let (glyph, until) = self.users.lock().unwrap().get(id)?.status.clone()?;
        (until <= 0 || until > chrono::Utc::now().timestamp()).then_some(glyph)
    }

    pub fn avatar(&self, id: &str) -> Option<String> {
        self.users.lock().unwrap().get(id).and_then(|u| u.avatar.clone())
    }

    pub fn bot(&self, id: &str) -> Option<String> {
        self.bots.lock().unwrap().get(id).cloned()
    }

    /// A user group's handle, without its `@`.
    pub fn group(&self, id: &str) -> Option<String> {
        self.groups.lock().unwrap().get(id).map(|g| g.handle.clone()).filter(|h| !h.is_empty())
    }

    pub fn in_group(&self, id: &str, user: &str) -> bool {
        self.groups.lock().unwrap().get(id).is_some_and(|g| g.members.contains(user))
    }

    /// The groups changed: read again at the next message that names one.
    pub fn forget_groups(&self) {
        let known = std::mem::take(&mut *self.groups.lock().unwrap());
        self.unknown.lock().unwrap().retain(|id| !id.starts_with('S') && !known.contains_key(id));
    }

    /// What `files.info` said of a file.
    pub fn file(&self, id: &str) -> Option<Value> {
        self.files.lock().unwrap().get(id).cloned()
    }

    fn missing(&self, ids: impl IntoIterator<Item = String>, known: impl Fn(&str) -> bool) -> Vec<String> {
        let unknown = self.unknown.lock().unwrap();
        let mut ids: Vec<String> =
            ids.into_iter().filter(|id| !id.is_empty() && !known(id) && !unknown.contains(id)).collect();
        ids.sort();
        ids.dedup();
        ids
    }

    /// `users.info` for each id not read yet, a few at a time: someone only
    /// known by username (me, at sign-in) still is. A refusal is remembered; a
    /// network failure leaves the id to the next page.
    pub async fn ensure(&self, rest: &RestClient, ids: impl IntoIterator<Item = String>) {
        let missing = self.missing(ids, |id| self.fetched(id));
        for chunk in missing.chunks(CONCURRENCY) {
            let fetches = chunk.iter().map(|id| async move {
                (id, rest.post("users.info", CallOptions::params([("user", id.as_str())])).await)
            });
            for (id, answer) in futures_util::future::join_all(fetches).await {
                match answer {
                    Ok(body) => match body.get("user").and_then(User::from_json) {
                        Some(user) => self.remember(user),
                        None => _ = self.unknown.lock().unwrap().insert(id.clone()),
                    },
                    Err(e) if e.error.as_deref() == Some("user_not_found") => {
                        _ = self.unknown.lock().unwrap().insert(id.clone())
                    }
                    Err(_) => {}
                }
            }
        }
    }

    /// The whole of `usergroups.list` once one of the ids is not known: Slack
    /// answers for no single group.
    pub async fn ensure_groups(&self, rest: &RestClient, ids: impl IntoIterator<Item = String>) {
        let missing = self.missing(ids, |id| self.groups.lock().unwrap().contains_key(id));
        if missing.is_empty() {
            return;
        }
        match rest.post("usergroups.list", CallOptions::params([("include_users", "true")])).await {
            Ok(body) => {
                let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
                let read = body.get("usergroups").and_then(Value::as_array).into_iter().flatten().map(|g| {
                    let members = g.get("users").and_then(Value::as_array).into_iter().flatten();
                    let members = members.filter_map(|u| u.as_str().map(str::to_owned)).collect();
                    (text(g, "id"), Group { handle: text(g, "handle"), members })
                });
                let groups: HashMap<String, Group> = read.collect();
                let mut unknown = self.unknown.lock().unwrap();
                unknown.extend(missing.into_iter().filter(|id| !groups.contains_key(id)));
                *self.groups.lock().unwrap() = groups;
            }
            Err(e) if e.understood => self.unknown.lock().unwrap().extend(missing),
            Err(_) => {}
        }
    }

    /// `files.info` for each file id not read yet. One Slack will not show is asked once.
    pub async fn ensure_files(&self, rest: &RestClient, ids: impl IntoIterator<Item = String>) {
        let missing = self.missing(ids, |id| self.files.lock().unwrap().contains_key(id));
        for chunk in missing.chunks(CONCURRENCY) {
            let fetches = chunk.iter().map(|id| async move {
                (id, rest.post("files.info", CallOptions::params([("file", id.as_str())])).await)
            });
            for (id, answer) in futures_util::future::join_all(fetches).await {
                match answer.as_ref().map(|body| body.get("file").filter(|f| f.is_object())) {
                    Ok(Some(file)) => _ = self.files.lock().unwrap().insert(id.clone(), file.clone()),
                    Ok(None) => _ = self.unknown.lock().unwrap().insert(id.clone()),
                    Err(e) if e.understood => _ = self.unknown.lock().unwrap().insert(id.clone()),
                    Err(_) => {}
                }
            }
        }
    }

    /// `bots.info` for each bot id not known yet: its name.
    pub async fn ensure_bots(&self, rest: &RestClient, ids: impl IntoIterator<Item = String>) {
        let missing = self.missing(ids, |id| self.bots.lock().unwrap().contains_key(id));
        for chunk in missing.chunks(CONCURRENCY) {
            let fetches = chunk.iter().map(|id| async move {
                (id, rest.post("bots.info", CallOptions::params([("bot", id.as_str())])).await)
            });
            for (id, answer) in futures_util::future::join_all(fetches).await {
                let name =
                    answer.as_ref().ok().and_then(|b| b.pointer("/bot/name")?.as_str()).filter(|n| !n.is_empty());
                match (name, &answer) {
                    (Some(name), _) => _ = self.bots.lock().unwrap().insert(id.clone(), name.to_owned()),
                    (None, Ok(_)) => _ = self.unknown.lock().unwrap().insert(id.clone()),
                    (None, Err(e)) if e.understood => _ = self.unknown.lock().unwrap().insert(id.clone()),
                    (None, Err(_)) => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_prefer_the_display_name_then_the_real_name() {
        let user = |profile: Value| User::from_json(&json!({"id": "U001", "name": "alice", "profile": profile}));
        let shown = |profile| user(profile).unwrap().display.unwrap();
        assert_eq!(shown(json!({"display_name": "Ali", "real_name": "Alice A"})), "Ali");
        assert_eq!(shown(json!({"display_name": " ", "real_name": "Alice A"})), "Alice A");
        assert_eq!(shown(json!({})), "alice");
        let avatar = user(json!({"image_72": "https://avatars.example.test/a.png"})).unwrap().avatar;
        assert_eq!(avatar.as_deref(), Some("https://avatars.example.test/a.png"));
        assert!(user(json!({"image_72": "http://plain.example.test/a.png"})).unwrap().avatar.is_none());
        assert_eq!(user(json!({})).unwrap().username, "alice");
    }

    #[test]
    fn only_new_ids_are_asked_once_each() {
        let directory = Directory::default();
        directory.remember(User { id: "U001".into(), username: "alice".into(), ..Default::default() });
        directory.unknown.lock().unwrap().insert("U003".into());
        let ids = ["U002", "U001", "U002", "", "U003", "U004"].map(str::to_owned);
        let missing = directory.missing(ids, |id| directory.users.lock().unwrap().contains_key(id));
        assert_eq!(missing, ["U002", "U004"]);
        assert_eq!(directory.id_of("alice").as_deref(), Some("U001"));
    }

    #[test]
    fn someone_stored_by_username_alone_is_still_read() {
        let directory = Directory::default();
        directory.remember(User { id: "U000".into(), username: "me".into(), ..Default::default() });
        assert!(!directory.fetched("U000"));
        directory.remember(User::from_json(&json!({"id": "U000", "name": "me"})).unwrap());
        assert!(directory.fetched("U000"));
    }

    #[test]
    fn profile_status_text_expires_even_without_an_emoji() {
        let user =
            User::from_json(&json!({"id":"U1", "profile":{"status_text":" Away ", "status_expiration":10}})).unwrap();
        assert_eq!(user.active_status(9).as_deref(), Some("Away"));
        assert_eq!(user.active_status(10), None);
        let user = User::from_json(&json!({"id":"U1", "profile":{"status_text":"Busy"}})).unwrap();
        assert_eq!(user.active_status(99).as_deref(), Some("Busy"));
    }

    #[test]
    fn the_status_emoji_shows_while_it_lasts() {
        let read = |profile: Value| {
            let directory = Directory::default();
            directory.remember(User::from_json(&json!({"id": "U001", "name": "alice", "profile": profile})).unwrap());
            directory.status_emoji("U001")
        };
        let given = json!({"status_emoji": ":star_of_david:", "status_emoji_display_info": [{"unicode": "2721-fe0f"}]});
        assert_eq!(read(given).as_deref(), Some("\u{2721}\u{FE0F}"));
        assert_eq!(
            read(json!({"status_emoji": ":female-office-worker:"})).as_deref(),
            Some("\u{1F469}\u{200D}\u{1F4BC}")
        );
        assert_eq!(read(json!({"status_emoji": ":issou:"})), None, "a custom emoji is no glyph");
        assert_eq!(read(json!({"status_emoji": ":tada:", "status_expiration": 1})), None, "expired");
        assert_eq!(read(json!({})), None);
    }
}
