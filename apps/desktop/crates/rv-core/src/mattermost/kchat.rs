use super::sync::MmSync;
use crate::call_ring::{CallSignal, RING_MS};
use crate::rest::{CallOptions, RestError};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct State {
    meetings: HashMap<String, Meeting>,
    posts: std::collections::VecDeque<(String, String)>,
    absences: HashMap<String, (i64, i64)>,
    revision: u64,
}

struct Meeting {
    url: String,
    room: String,
    owner: bool,
    joined: bool,
    group_caller: Option<String>,
}

pub(super) fn valid(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn absence(value: &Value) -> Option<(i64, i64)> {
    let (a, b) = (value["start"].as_i64()?, value["end"].as_i64()?);
    (a <= b).then_some((a, b))
}

impl State {
    pub fn absent(&self, user: &str, now: i64) -> bool {
        self.absences.get(user).is_some_and(|(a, b)| (*a..=*b).contains(&now))
    }

    pub fn update(&mut self, data: &Value) {
        let Some(user) = data["user_id"].as_str() else { return };
        if let Some(window) = absence(&data["scheduled_absence"]) {
            self.absences.insert(user.to_owned(), window);
        } else if data.get("scheduled_absence") == Some(&Value::Null) {
            self.absences.remove(user);
        } else {
            return;
        }
        self.revision += 1;
    }

    pub fn group_caller(&self, id: &str) -> Option<String> {
        self.meetings.get(id)?.group_caller.clone()
    }

    pub fn post(&mut self, mut signal: CallSignal) -> CallSignal {
        match &mut signal {
            CallSignal::Call { message_id, call_id, .. } => {
                if self.posts.len() >= 200 {
                    self.posts.pop_front();
                }
                self.posts.push_back((message_id.clone(), call_id.clone()));
                *message_id = format!("kmeet:{call_id}");
            }
            CallSignal::Over { message_id } => {
                if let Some((_, id)) = self.posts.iter().rev().find(|(post, _)| post == message_id) {
                    self.meetings.remove(id);
                    *message_id = format!("kmeet:{id}");
                }
            }
        }
        signal
    }

    pub fn event(&mut self, name: &str, data: &Value, me: &str, kind: Option<&str>) -> Option<CallSignal> {
        let room = data["channel_id"].as_str()?;
        let user = data["user_id"].as_str();
        let link = data["url"].as_str().filter(|s| !s.is_empty());
        if name == "conference_added" {
            let id = data["id"].as_str().filter(|id| valid(id))?;
            let url = link.filter(|url| super::translate::is_kmeet(url))?;
            let ts = data["create_at"].as_i64()?;
            if !matches!(kind, Some("D" | "G")) || chrono::Utc::now().timestamp_millis().abs_diff(ts) > RING_MS as u64 {
                return None;
            }
            let caller = user?;
            self.meetings.entry(id.to_owned()).or_insert_with(|| Meeting {
                room: room.to_owned(),
                url: url.to_owned(),
                owner: caller == me,
                joined: false,
                group_caller: (kind == Some("G")).then(|| caller.to_owned()),
            });
            return Some(CallSignal::Call {
                rid: room.to_owned(),
                message_id: format!("kmeet:{id}"),
                call_id: id.to_owned(),
                author_id: caller.to_owned(),
                ts,
            });
        }
        let mut ids = self.meetings.iter().filter(|(id, m)| {
            m.room == room
                && link.is_none_or(|url| url == m.url)
                && data["conference_id"].as_str().is_none_or(|target| target == id.as_str())
        });
        let id = ids.next()?.0.clone();
        if ids.next().is_some() {
            return None;
        }
        match name {
            "conference_user_connected" if user == Some(me) => self.meetings.get_mut(&id)?.joined = true,
            "conference_user_disconnected" | "conference_user_denied" if user == Some(me) => {
                self.meetings.remove(&id);
            }
            "conference_deleted" => {
                self.meetings.remove(&id);
            }
            _ => return None,
        }
        Some(CallSignal::Over { message_id: format!("kmeet:{id}") })
    }
}

impl MmSync {
    pub async fn load_absences(&self) -> Result<(), RestError> {
        let revision = self.state.lock().unwrap().revision;
        let me = self.rest().get("users/me", CallOptions::default()).await?;
        let Some(team) = me["team_id"].as_str().filter(|t| valid(t)) else { return Ok(()) };
        let mut snapshot = HashMap::new();
        for page in 0..500 {
            let params =
                CallOptions::params([("page", page.to_string()), ("per_page", "200".into()), ("status", "1".into())]);
            let rows = self.rest().get(&format!("teams/{team}/members"), params).await?;
            let Some(rows) = rows.as_array() else { break };
            for row in rows {
                if let (Some(user), Some(window)) = (row["user_id"].as_str(), absence(&row["scheduled_absence"])) {
                    snapshot.insert(user.to_owned(), window);
                }
            }
            if rows.len() < 200 {
                let mut state = self.state.lock().unwrap();
                if state.revision == revision {
                    state.absences = snapshot;
                    state.revision += 1;
                }
                break;
            }
        }
        Ok(())
    }

    pub async fn meeting(&self, room: Option<&str>, id: Option<&str>) -> Result<String, RestError> {
        let data = super::actions::conference(self.rest(), room, id).await?;
        let link = super::actions::meeting(&data)?;
        if let Some(key) = id.or_else(|| data["id"].as_str()).filter(|s| valid(s)) {
            let mut state = self.state.lock().unwrap();
            let url = data["url"].as_str().unwrap_or_default().to_owned();
            let room = room.or_else(|| data["channel_id"].as_str()).unwrap_or_default().to_owned();
            state
                .meetings
                .entry(key.to_owned())
                .and_modify(|m| {
                    m.url.clone_from(&url);
                    m.owner |= id.is_none();
                })
                .or_insert(Meeting { url, room, owner: id.is_none(), joined: false, group_caller: None });
        }
        Ok(link)
    }

    pub async fn finish_meeting(&self, link: &str) -> Result<(), RestError> {
        let url = link.split('?').next().unwrap_or_default();
        let (id, action) = {
            let mut state = self.state.lock().unwrap();
            let Some(id) = state.meetings.iter().find(|(_, m)| m.url == url).map(|(id, _)| id.clone()) else {
                return Ok(());
            };
            let m = state.meetings.remove(&id).unwrap();
            (
                id,
                if m.joined {
                    "leave"
                } else if m.owner {
                    "cancel"
                } else {
                    "decline"
                },
            )
        };
        self.rest().post(&format!("conferences/{id}/{action}"), CallOptions::default()).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn absence_clears_and_includes_both_boundaries() {
        let mut state = State::default();
        state.update(&json!({"user_id":"u","scheduled_absence":{"start":10,"end":20}}));
        assert!(state.absent("u", 10) && state.absent("u", 20));
        assert!(!state.absent("u", 21));
        state.update(&json!({"user_id":"u","scheduled_absence":null}));
        assert!(!state.absent("u", 15));
    }
    #[test]
    fn conference_events_follow_one_room_and_one_meeting() {
        let mut state = State::default();
        let data = json!({"id":"abc","channel_id":"r","user_id":"peer","url":"https://kmeet.infomaniak.com/one","create_at":chrono::Utc::now().timestamp_millis()});
        assert!(state.event("conference_added", &data, "me", Some("P")).is_none());
        assert!(matches!(state.event("conference_added", &data, "me", Some("G")), Some(CallSignal::Call { .. })));
        assert!(state.event("conference_user_denied", &data, "me", None).is_none());
        assert!(
            state
                .event(
                    "conference_deleted",
                    &json!({"channel_id":"r","url":"https://kmeet.infomaniak.com/two"}),
                    "me",
                    None
                )
                .is_none()
        );
        assert!(matches!(state.event("conference_deleted", &data, "me", None), Some(CallSignal::Over { .. })));
        assert!(state.meetings.is_empty());
    }
}
