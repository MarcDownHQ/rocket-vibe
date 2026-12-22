use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Accounts,
    Rooms,
    Read,
    Search,
    Send,
}

impl Tool {
    fn spec(self) -> (&'static str, &'static str, &'static [&'static str], &'static [&'static str]) {
        match self {
            Self::Accounts => ("list_accounts", "List saved desktop accounts and their IDs.", &[], &[]),
            Self::Rooms => (
                "list_rooms",
                "List rooms for an account. Optionally filter by name and page with offset.",
                &["account"],
                &["query", "limit", "offset"],
            ),
            Self::Read => (
                "read_messages",
                "Read recent messages in chronological order without marking the room read.",
                &["account", "room"],
                &["limit"],
            ),
            Self::Search => (
                "search_messages",
                "Search one room on the server, or locally for WhatsApp.",
                &["account", "room", "query"],
                &["limit"],
            ),
            Self::Send => (
                "send_message",
                "Queue plain text in a room only on explicit request. Submission does not confirm delivery. Check before retrying.",
                &["account", "room", "text"],
                &[],
            ),
        }
    }

    fn enabled(allow_send: bool) -> impl Iterator<Item = Self> {
        [Self::Accounts, Self::Rooms, Self::Read, Self::Search, Self::Send]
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
    pub limit: usize,
    pub offset: usize,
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
        let text = string("text")?;
        if text.len() > 32768 {
            return Err("Message exceeds 32768 bytes");
        }
        Ok(Self {
            tool,
            account: string("account")?,
            room: string("room")?,
            query: string("query")?,
            text: text.trim(),
            limit: number("limit", 30, 1, 100)? as usize,
            offset: number("offset", 0, 0, 1000000)? as usize,
        })
    }
}
