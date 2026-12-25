use chrono::{Days, Local, NaiveDate, NaiveTime, TimeZone};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Accounts,
    Rooms,
    Read,
    Messages,
    Search,
    Send,
}

impl Tool {
    fn spec(self) -> (&'static str, &'static str, &'static [&'static str], &'static [&'static str]) {
        match self {
            Self::Accounts => ("list_accounts", "List saved desktop accounts and their IDs.", &[], &[]),
            Self::Rooms => (
                "list_rooms",
                "List rooms for an account, latest activity first. Optionally filter by name and by the date of the last activity, and page with offset. lastActivity is null where the server gives no date (Teams channels); a date filter leaves those rooms out and counts them in undatedRooms. On some servers a reply inside a thread does not move it.",
                &["account"],
                &["query", "since", "until", "limit", "offset"],
            ),
            Self::Read => (
                "read_messages",
                "Read one room without marking it read: its latest messages, or those between since and until, thread replies included. Each page is in chronological order and nextCursor leads to the older page. complete is true once everything asked for was read; gaps say what could not be.",
                &["account", "room"],
                &["since", "until", "limit", "cursor"],
            ),
            Self::Messages => (
                "list_messages",
                "List the messages written since a date in every room of an account, or in one, without marking anything read. mine keeps only what the account's user wrote. Pages go room by room, so read on with nextCursor, even after an empty page, until it is null. complete is true only when the whole range was read; gaps say what could not be.",
                &["account", "since"],
                &["until", "room", "mine", "limit", "cursor"],
            ),
            Self::Search => (
                "search_messages",
                "Search one room on the server, or locally for WhatsApp. more says that hits beyond the limit were left out; the server may cap its own results too.",
                &["account", "room", "query"],
                &["limit"],
            ),
            Self::Send => (
                "send_message",
                "Queue plain text in a room only on explicit request. Needs every RocketVibe window of this profile closed. Submission does not confirm delivery. Check before retrying.",
                &["account", "room", "text"],
                &[],
            ),
        }
    }

    fn enabled(allow_send: bool) -> impl Iterator<Item = Self> {
        [Self::Accounts, Self::Rooms, Self::Read, Self::Messages, Self::Search, Self::Send]
            .into_iter()
            .filter(move |tool| *tool != Self::Send || allow_send)
    }
}

pub fn list(allow_send: bool) -> Vec<Value> {
    Tool::enabled(allow_send).map(|tool| {
        let (name, description, required, optional) = tool.spec();
        let mut properties = json!({});
        for &field in required.iter().chain(optional) {
            properties[field] = match field {
                "limit" => json!({"type":"integer","minimum":1,"maximum":100,"default":30}),
                "offset" => json!({"type":"integer","minimum":0,"maximum":1000000}),
                "account" => json!({"type":"string","description":"Account ID from list_accounts"}),
                "room" => json!({"type":"string","description":"Room ID from list_rooms"}),
                "mine" => json!({"type":"boolean","default":false}),
                "since" => json!({"type":"string","description":"Start, included: a day (2026-12-01, from its first instant here) or an RFC 3339 instant"}),
                "until" => json!({"type":"string","description":"End, included: a day (2026-12-01, to its last instant here) or an RFC 3339 instant. Now by default"}),
                "cursor" => json!({"type":"string","minLength":1,"description":"nextCursor of the previous page, with the same other arguments"}),
                _ => json!({"type":"string","minLength":1}),
            };
        }
        json!({
            "name":name, "description":description,
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
            "annotations":{"readOnlyHint":tool != Tool::Send, "idempotentHint":tool != Tool::Send}
        })
    }).collect()
}

pub struct Call<'a> {
    pub tool: Tool,
    pub account: &'a str,
    pub room: &'a str,
    pub query: &'a str,
    pub text: &'a str,
    pub cursor: &'a str,
    /// Milliseconds since the epoch, both included.
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub mine: bool,
    pub limit: usize,
    pub offset: usize,
}

/// An RFC 3339 instant, or the first or last instant of a local day.
fn instant(text: &str, end: bool) -> Option<i64> {
    if let Ok(at) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(at.timestamp_millis());
    }
    let day = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    let first = |day: NaiveDate| {
        let midnight = day.and_time(NaiveTime::MIN);
        // A clock moved forward at midnight skips the day's first instants.
        (0..4).find_map(|hour| Local.from_local_datetime(&(midnight + chrono::TimeDelta::hours(hour))).earliest())
    };
    let at = |day| first(day).map(|at| at.timestamp_millis());
    if end { at(day.checked_add_days(Days::new(1))?).map(|next| next - 1) } else { at(day) }
}

impl<'a> Call<'a> {
    pub fn parse(params: &'a Value, allow_send: bool) -> Result<Self, &'static str> {
        let tool = Tool::enabled(allow_send).find(|t| params["name"] == t.spec().0).ok_or("Unknown tool")?;
        let (_, _, required, optional) = tool.spec();
        let args = &params["arguments"];
        if let Some(fields) = args.as_object() {
            if fields.keys().any(|k| !required.contains(&k.as_str()) && !optional.contains(&k.as_str())) {
                return Err("Unexpected argument");
            }
        } else if params.get("arguments").is_some() {
            return Err("Expected an arguments object");
        }
        let string = |key| match args.get(key) {
            None if !required.contains(&key) => Ok(""),
            Some(Value::String(s)) if !s.trim().is_empty() && !s.contains('\0') => Ok(s.as_str()),
            _ => Err("Expected a non-empty string argument"),
        };
        let number = |key: &str, default, min, max| match args.get(key) {
            None => Ok(default),
            Some(v) => v.as_u64().filter(|n| (min..=max).contains(n)).ok_or("Invalid limit or offset"),
        };
        let date = |key, end| match string(key)? {
            "" => Ok(None),
            text => instant(text.trim(), end)
                .map(Some)
                .ok_or("Expected a day such as 2026-12-01 or an RFC 3339 instant with its offset"),
        };
        let text = string("text")?;
        if text.len() > 32768 {
            return Err("Message exceeds 32768 bytes");
        }
        let (since, until) = (date("since", false)?, date("until", true)?);
        if since.zip(until).is_some_and(|(since, until)| since > until) {
            return Err("since is after until");
        }
        Ok(Self {
            tool,
            account: string("account")?,
            room: string("room")?,
            query: string("query")?,
            text: text.trim(),
            cursor: string("cursor")?,
            since,
            until,
            mine: args.get("mine").map_or(Some(false), Value::as_bool).ok_or("Expected true or false")?,
            limit: number("limit", 30, 1, 100)? as usize,
            offset: number("offset", 0, 0, 1000000)? as usize,
        })
    }
}
