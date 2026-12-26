//! Which live messages deserve a desktop notification, and what it says.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rv_teams::translate::GROUP_MARK;
use serde_json::Value;

use crate::normalize::Message;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Incoming {
    pub rid: String,
    pub id: String,
    pub author: String,
    pub room_name: String,
    pub direct: bool,
    /// Without content for an encrypted message: the notification never shows ciphertext.
    pub body: Option<String>,
    pub mentions_me: bool,
    /// The author's photo, as a media path (`Session::user_avatar`).
    pub avatar: Option<String>,
    /// The message's first picture, as a media path; never an encrypted one.
    pub image: Option<String>,
}

/// A live message from someone else.
#[derive(Debug)]
pub struct Heard {
    pub message: Message,
    /// Whether the account's server addresses it to me: a mention, a group or
    /// a keyword of mine, a thread I follow. `None`: only the text can tell.
    pub for_me: Option<bool>,
}

fn mentions_in(node: &Value, names: &[&str]) -> bool {
    match node {
        Value::Array(items) => items.iter().any(|n| mentions_in(n, names)),
        Value::Object(map) => {
            let is_mention = map.get("type").and_then(Value::as_str) == Some("MENTION_USER");
            let target = map.get("value").and_then(|v| v.get("value")).and_then(Value::as_str);
            let group = map.get("group") == Some(&Value::Bool(true));
            (is_mention && (group || target.is_some_and(|t| names.contains(&t))))
                || map.values().any(|v| mentions_in(v, names))
        }
        _ => false,
    }
}

/// `@me`, `@all` or `@here`, from the parsed markdown, else from the text.
pub fn mentions_me(message: &Message, me: &str) -> bool {
    mentions(message.md.as_deref(), message.text.as_deref(), me)
}

/// `mentions_me` over a message's parsed markdown (`md`) and text, as a
/// stored row keeps them (`activity`).
pub fn mentions(md: Option<&str>, text: Option<&str>, me: &str) -> bool {
    let names = [me, "all", "here"];
    if let Some(md) = md.and_then(|m| serde_json::from_str::<Value>(m).ok()) {
        return mentions_in(&md, &names);
    }
    names_in_text(text, &names) || text.is_some_and(|t| t.contains(&format!("@{GROUP_MARK}")))
}

/// One of `words` in the text, whole and in any case, as the server looks for
/// highlight words: never inside a longer word nor as an emoji's `:word:`.
pub fn highlighted(text: Option<&str>, words: &[String]) -> bool {
    let text = text.unwrap_or_default();
    let in_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    words.iter().map(|word| word.trim()).filter(|word| !word.is_empty()).any(|word| {
        text.char_indices().any(|(at, _)| {
            let mut rest = text[at..].chars();
            let found =
                word.chars().all(|c| rest.next().is_some_and(|d| c == d || c.to_lowercase().eq(d.to_lowercase())));
            let (before, after) = (text[..at].chars().next_back(), rest.next());
            found && !in_word(before) && !in_word(after) && (before, after) != (Some(':'), Some(':'))
        })
    })
}

/// A word `@<name>` in the text, for one of `names`, whatever its case and
/// the punctuation around it.
pub fn names_in_text(text: Option<&str>, names: &[&str]) -> bool {
    let text = text.unwrap_or_default();
    let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
    text.match_indices('@').any(|(at, _)| {
        if text[..at].chars().next_back().is_some_and(|c| in_name(c) || matches!(c, '@' | '.')) {
            return false;
        }
        names.iter().filter(|name| !name.is_empty()).any(|name| {
            let mut rest = text[at + 1..].chars();
            let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
            name.chars().all(|c| rest.next().is_some_and(|d| same(c, d)))
                && match rest.next() {
                    Some('.') => !rest.next().is_some_and(in_name),
                    next => !next.is_some_and(in_name),
                }
        })
    })
}

/// `all`, `nothing`, and otherwise (`mention`, `default`) DMs and mentions.
pub fn wanted(preference: &str, incoming: &Incoming) -> bool {
    match preference {
        "all" => true,
        "nothing" => false,
        _ => incoming.direct || incoming.mentions_me,
    }
}

/// The preference a room's messages follow: its own choice over the
/// account's, and nothing at all once another client silenced it
/// (`disableNotifications`).
pub fn room_preference<'a>(account: &'a str, own: Option<&'a str>, silenced: bool) -> &'a str {
    if silenced { "nothing" } else { own.unwrap_or(account) }
}

/// One line for the notification: the quote prefix and shortcodes resolved,
/// a file's name when there is no text.
pub fn body_of(message: &Message) -> String {
    let text = crate::actions::strip_quote_prefix(message.text.as_deref().unwrap_or_default()).trim().to_owned();
    if !text.is_empty() {
        return crate::emoji::replace_shortcodes(&text);
    }
    let files = crate::content::files(message.attachments.as_deref());
    let images = crate::media::image_attachments(message.attachments.as_deref());
    match (files.first(), images.first()) {
        (Some(f), _) => format!("📎 {}", f.title),
        (None, Some(i)) => format!("🖼️ {}", i.title.clone().unwrap_or_default()),
        _ => carried(message.attachments.as_deref()),
    }
}

/// What a message without words of its own carries: a card's, else the
/// message it forwards.
fn carried(attachments: Option<&str>) -> String {
    let card = crate::content::cards(attachments).into_iter().find_map(|card| card.title.or(card.text));
    let quote =
        || crate::content::quotes(attachments).into_iter().map(|quote| quote.text).find(|text| !text.is_empty());
    let line = card.or_else(quote).unwrap_or_default();
    crate::emoji::replace_shortcodes(line.lines().next().unwrap_or_default())
}

/// Messages of one room closer together than this make one burst, which
/// sounds once.
pub const BURST: Duration = Duration::from_secs(2);

/// Which notifications sound: the first of a room's burst only.
#[derive(Debug, Default)]
pub struct Bursts {
    last: HashMap<String, Instant>,
}

impl Bursts {
    /// Whether a notification of `room` at `now` sounds; each one prolongs its burst.
    pub fn loud(&mut self, room: &str, now: Instant) -> bool {
        self.last.retain(|_, at| now.saturating_duration_since(*at) < BURST);
        self.last.insert(room.to_owned(), now).is_none()
    }
}

/// What to do once the notification server answered.
#[derive(Debug, PartialEq, Eq)]
pub enum Next<T> {
    Idle,
    /// Send this notification, replacing the given id (0: none).
    Send(u32, T),
    /// The room was withdrawn meanwhile: close what was just shown.
    Close(u32),
}

/// One notification per room where the server hands out the ids to replace
/// (`org.freedesktop.Notifications`): a room's next notification leaves only
/// once the previous one has its id, the latest of those waiting replacing
/// the others, so a burst replaces one notification instead of stacking.
#[derive(Debug)]
pub struct Replacements<T> {
    shown: HashMap<String, u32>,
    in_flight: HashMap<String, Waiting<T>>,
}

#[derive(Debug)]
struct Waiting<T> {
    next: Option<T>,
    withdrawn: bool,
}

impl<T> Default for Replacements<T> {
    fn default() -> Self {
        Self { shown: HashMap::new(), in_flight: HashMap::new() }
    }
}

impl<T> Replacements<T> {
    /// A notification for `room`: to send now with the id it replaces, or
    /// held until the one in flight is answered.
    pub fn submit(&mut self, room: &str, notification: T) -> Option<(u32, T)> {
        if let Some(waiting) = self.in_flight.get_mut(room) {
            waiting.next = Some(notification);
            waiting.withdrawn = false;
            return None;
        }
        self.in_flight.insert(room.to_owned(), Waiting { next: None, withdrawn: false });
        Some((self.shown.get(room).copied().unwrap_or(0), notification))
    }

    /// The server answered `room`'s notification in flight with its id
    /// (none on a failure).
    pub fn sent(&mut self, room: &str, id: Option<u32>) -> Next<T> {
        let Some(waiting) = self.in_flight.remove(room) else { return Next::Idle };
        if waiting.withdrawn {
            return id.map_or(Next::Idle, Next::Close);
        }
        if let Some(id) = id {
            self.shown.insert(room.to_owned(), id);
        }
        match waiting.next {
            Some(next) => {
                self.in_flight.insert(room.to_owned(), Waiting { next: None, withdrawn: false });
                Next::Send(self.shown.get(room).copied().unwrap_or(0), next)
            }
            None => Next::Idle,
        }
    }

    pub fn is_current(&self, room: &str, id: u32) -> bool {
        self.shown.get(room) == Some(&id)
    }

    /// The server closed notification `id` of `room`.
    pub fn closed(&mut self, room: &str, id: u32) {
        if self.shown.get(room) == Some(&id) {
            self.shown.remove(room);
        }
    }

    /// The room's notification goes: the id to close, and whatever is in
    /// flight is closed once answered.
    pub fn withdraw(&mut self, room: &str) -> Option<u32> {
        if let Some(waiting) = self.in_flight.get_mut(room) {
            waiting.next = None;
            waiting.withdrawn = true;
        }
        self.shown.remove(room)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_action_targets_only_the_current_room_notice() {
        let mut rooms = Replacements::default();
        rooms.submit("r", ());
        rooms.sent("r", Some(5));
        assert!(rooms.is_current("r", 5));
        assert!(!rooms.is_current("r", 6));
        rooms.submit("r", ());
        rooms.sent("r", Some(7));
        assert!(!rooms.is_current("r", 5));
        rooms.withdraw("r");
        assert!(!rooms.is_current("r", 7));
    }
    use serde_json::json;

    fn message(text: &str, md: Option<Value>) -> Message {
        Message { text: Some(text.into()), md: md.map(|m| m.to_string()), ..Default::default() }
    }

    #[test]
    fn mentions() {
        let md = json!([{"type":"PARAGRAPH","value":[{"type":"MENTION_USER","value":{"type":"PLAIN_TEXT","value":"alice"}}]}]);
        assert!(mentions_me(&message("@alice hi", Some(md)), "alice"));
        assert!(mentions_me(&message("hey @here, look", None), "alice"));
        assert!(mentions_me(&message("@\u{2060}ID Capture\u{2060} hello", None), "alice"));
        assert!(!mentions_me(&message("mail alice@x.org", None), "alice"));
        assert!(!mentions_me(&message("@alicette", None), "alice"));
        for text in
            ["thanks @alice.", "(@alice)", "**@alice**", "@Alice", "ask @alice... now", "@alice's turn", "@all!"]
        {
            assert!(mentions_me(&message(text, None), "alice"), "{text}");
        }
        for text in ["@alice.b", "@alice-b", "a.@alice", "@@alice", "alice", "@"] {
            assert!(!mentions_me(&message(text, None), "alice"), "{text}");
        }
        assert!(!names_in_text(Some("@ hello"), &[""]));
    }

    #[test]
    fn highlight_words_are_found_whole() {
        let words = ["zebra", "blue whale", "\u{e9}t\u{e9}", "c++", " "].map(str::to_owned);
        for text in [
            "I saw a zebra today",
            "Zebra, really",
            "(ZEBRA)",
            "zebras and a zebra",
            "a Blue Whale!",
            "un \u{c9}t\u{c9}.",
            "in C++ now",
            "re: zebra",
        ] {
            assert!(highlighted(Some(text), &words), "{text}");
        }
        for text in ["zebras everywhere", "a_zebra", "zebra2", ":zebra:", "blue", "l'\u{e9}t\u{e9}s", "", " "] {
            assert!(!highlighted(Some(text), &words), "{text}");
        }
        assert!(!highlighted(None, &words) && !highlighted(Some("zebra"), &[]));
    }

    #[test]
    fn a_card_or_a_forwarded_message_says_what_it_holds() {
        let carrying = |attachments: serde_json::Value| {
            body_of(&Message { attachments: Some(attachments.to_string()), ..message("", None) })
        };
        assert_eq!(carrying(json!([{"title": "Build 42", "text": "passed"}])), "Build 42");
        assert_eq!(carrying(json!([{"text": "passed\nin 3 min"}])), "passed");
        assert_eq!(
            carrying(json!([{"text": "the plan\nsecond line", "message_link": "", "author_name": "Ada"}])),
            "the plan"
        );
        assert_eq!(carrying(json!([{"title": "plan.pdf", "title_link": "/f", "type": "file"}])), "📎 plan.pdf");
    }

    #[test]
    fn preferences() {
        let base = Incoming {
            rid: "r".into(),
            id: "m".into(),
            author: "bob".into(),
            room_name: "general".into(),
            direct: false,
            body: None,
            mentions_me: false,
            ..Default::default()
        };
        assert!(!wanted("default", &base));
        assert!(wanted("all", &base));
        assert!(wanted("mention", &Incoming { direct: true, ..base.clone() }));
        assert!(!wanted("nothing", &Incoming { mentions_me: true, ..base }));
    }

    #[test]
    fn a_rooms_own_choice_overrides_the_account() {
        let base = Incoming {
            rid: "r".into(),
            id: "m".into(),
            author: "bob".into(),
            room_name: "general".into(),
            direct: false,
            body: None,
            mentions_me: false,
            ..Default::default()
        };
        assert!(wanted(room_preference("default", Some("all"), false), &base));
        assert!(!wanted(room_preference("all", Some("nothing"), false), &base));
        let mention = Incoming { mentions_me: true, ..base.clone() };
        assert!(!wanted(room_preference("all", Some("mentions"), false), &base));
        assert!(wanted(room_preference("nothing", Some("mentions"), false), &mention));
        assert!(wanted(room_preference("all", None, false), &base), "no choice of its own: the account's");
        assert!(!wanted(room_preference("all", Some("all"), true), &mention), "silenced by another client");
    }

    #[test]
    fn bodies() {
        assert_eq!(body_of(&message("[ ](http://x/c?msg=1) sure :smile:", None)), "sure 😄");
        let file = Message {
            attachments: Some(json!([{"title":"doc.pdf","title_link":"/f/doc.pdf"}]).to_string()),
            ..Default::default()
        };
        assert_eq!(body_of(&file), "📎 doc.pdf");
    }

    #[test]
    fn a_burst_in_a_room_sounds_once() {
        let mut bursts = Bursts::default();
        let start = Instant::now();
        assert!(bursts.loud("a", start));
        assert!(!bursts.loud("a", start + Duration::from_millis(500)));
        assert!(bursts.loud("b", start + Duration::from_millis(600)));
        assert!(!bursts.loud("a", start + Duration::from_millis(2000)));
        assert!(bursts.loud("a", start + Duration::from_millis(4100)));
    }

    #[test]
    fn a_burst_waits_for_the_id_it_replaces() {
        let mut r = Replacements::default();
        assert_eq!(r.submit("a", 1), Some((0, 1)));
        assert_eq!(r.submit("a", 2), None);
        assert_eq!(r.submit("a", 3), None);
        assert_eq!(r.submit("b", 9), Some((0, 9)));
        assert_eq!(r.sent("a", Some(7)), Next::Send(7, 3));
        assert_eq!(r.sent("a", Some(7)), Next::Idle);
        assert_eq!(r.submit("a", 4), Some((7, 4)));
        assert_eq!(r.sent("a", Some(7)), Next::Idle);
        assert_eq!(r.sent("b", Some(8)), Next::Idle);
        assert_eq!(r.submit("b", 10), Some((8, 10)));
    }

    #[test]
    fn a_failed_or_closed_notification_is_not_replaced() {
        let mut r = Replacements::default();
        assert_eq!(r.submit("a", 1), Some((0, 1)));
        assert_eq!(r.submit("a", 2), None);
        assert_eq!(r.sent("a", None), Next::Send(0, 2));
        assert_eq!(r.sent("a", Some(5)), Next::Idle);
        r.closed("a", 4);
        assert_eq!(r.submit("a", 3), Some((5, 3)));
        assert_eq!(r.sent("a", Some(5)), Next::Idle);
        r.closed("a", 5);
        assert_eq!(r.submit("a", 4), Some((0, 4)));
    }

    #[test]
    fn a_room_withdrawn_meanwhile_closes_what_comes_back() {
        let mut r = Replacements::default();
        assert_eq!(r.submit("a", 1), Some((0, 1)));
        assert_eq!(r.submit("a", 2), None);
        assert_eq!(r.withdraw("a"), None);
        assert_eq!(r.sent("a", Some(3)), Next::Close(3));
        assert_eq!(r.submit("a", 4), Some((0, 4)));
        assert_eq!(r.sent("a", Some(6)), Next::Idle);
        assert_eq!(r.withdraw("a"), Some(6));
        assert_eq!(r.submit("a", 5), Some((0, 5)));
        assert_eq!(r.withdraw("a"), None);
        assert_eq!(r.submit("a", 6), None);
        assert_eq!(r.sent("a", Some(8)), Next::Send(8, 6));
    }
}
