//! What a gap in the live connection hid, announced once it is over: one
//! notification per conversation, on its newest message.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::normalize::Message;
use crate::notify::Incoming;
use crate::store::{MessageRow, RoomRow};

/// The conversations read back after a gap. The others keep their unread
/// mark: Rocket.Chat answers ten such reads a minute.
pub const ROOMS: usize = 6;

/// A replay is over once nothing more came for this long...
pub const SETTLE: Duration = Duration::from_millis(1500);
/// ...and is announced after this long even if messages keep coming.
pub const LONGEST: Duration = Duration::from_secs(10);

/// What was known when the connection went, and what came live since.
#[derive(Debug, Default)]
pub struct Gap {
    rooms: HashMap<String, (i64, i64)>,
    heard: HashSet<String>,
}

impl Gap {
    pub fn new(rooms: &[RoomRow]) -> Gap {
        Gap { rooms: rooms.iter().map(|r| (r.rid.clone(), (r.last_ts, r.mentions))).collect(), heard: HashSet::new() }
    }

    pub fn hear(&mut self, id: &str) {
        self.heard.insert(id.to_owned());
    }

    pub fn heard(&self, id: &str) -> bool {
        self.heard.contains(id)
    }

    /// The newest message known before the gap; None for a conversation that
    /// began during it.
    pub fn since(&self, rid: &str) -> Option<i64> {
        self.rooms.get(rid).map(|(ts, _)| *ts)
    }

    pub fn mentioned(&self, room: &RoomRow) -> bool {
        room.mentions > self.rooms.get(&room.rid).map_or(0, |(_, mentions)| *mentions)
    }

    /// The conversations written to during the gap and not read since: those
    /// that name me first, then the direct ones, then the newest.
    pub fn moved<'a>(&self, rooms: &'a [RoomRow]) -> Vec<&'a RoomRow> {
        let mut moved: Vec<&RoomRow> =
            rooms.iter().filter(|r| r.last_ts > self.since(&r.rid).unwrap_or(0) && (r.unread > 0 || r.alert)).collect();
        moved.sort_by_key(|r| (!self.mentioned(r), r.kind != "d", std::cmp::Reverse(r.last_ts)));
        moved
    }
}

/// A stored message as the notification rules read it.
pub fn message(row: MessageRow) -> Message {
    Message {
        id: row.id,
        rid: row.rid,
        text: row.text,
        ts: row.ts,
        author_id: row.author_id,
        author_name: row.author,
        system_type: row.system_type,
        thread_id: row.thread_id,
        attachments: row.attachments,
        md: row.md,
        ..Message::default()
    }
}

/// One notification per conversation, from messages in arrival order: its
/// newest one, the title counting them when there are several.
pub fn gathered(messages: impl IntoIterator<Item = Incoming>) -> Vec<Incoming> {
    let mut out: Vec<(Incoming, i64)> = Vec::new();
    for incoming in messages {
        match out.iter_mut().find(|(kept, _)| kept.rid == incoming.rid) {
            Some((kept, count)) => {
                let mentions_me = kept.mentions_me || incoming.mentions_me;
                *kept = Incoming { mentions_me, ..incoming };
                *count += 1;
            }
            None => out.push((incoming, 1)),
        }
    }
    out.into_iter().map(|(incoming, count)| titled(incoming, count)).collect()
}

fn titled(mut incoming: Incoming, count: i64) -> Incoming {
    if count > 1 {
        let title = if incoming.direct { &mut incoming.author } else { &mut incoming.room_name };
        *title = format!("{title} · {}", crate::i18n::tn("notify.missed", count));
    }
    incoming
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(rid: &str, kind: &str, last_ts: i64, unread: i64, mentions: i64) -> RoomRow {
        RoomRow { rid: rid.into(), kind: kind.into(), last_ts, unread, mentions, ..RoomRow::default() }
    }

    fn incoming(rid: &str, id: &str, direct: bool) -> Incoming {
        Incoming {
            rid: rid.into(),
            id: id.into(),
            author: "Ana".into(),
            room_name: "general".into(),
            direct,
            body: Some(id.into()),
            ..Incoming::default()
        }
    }

    #[test]
    fn each_conversation_is_announced_once_on_its_newest_message() {
        crate::i18n::set(crate::i18n::Lang::En);
        let mut first = incoming("a", "a1", false);
        first.mentions_me = true;
        let out = gathered([first, incoming("b", "b1", true), incoming("a", "a2", false), incoming("a", "a3", false)]);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].id.as_str(), out[0].room_name.as_str()), ("a3", "general · 3 missed messages"));
        assert_eq!(out[0].author, "Ana");
        assert!(out[0].mentions_me);
        assert_eq!((out[1].id.as_str(), out[1].author.as_str()), ("b1", "Ana"));
        let direct = gathered([incoming("b", "b1", true), incoming("b", "b2", true)]);
        assert_eq!((direct[0].author.as_str(), direct[0].room_name.as_str()), ("Ana · 2 missed messages", "general"));
    }

    #[test]
    fn only_unread_conversations_that_moved_count_mentions_first() {
        let before = [room("a", "c", 10, 1, 0), room("b", "d", 10, 0, 0), room("c", "c", 10, 0, 1)];
        let gap = Gap::new(&before);
        let after = [
            room("a", "c", 10, 1, 0),
            room("b", "d", 20, 1, 0),
            room("c", "c", 30, 0, 1),
            room("d", "c", 15, 2, 1),
            room("e", "c", 50, 3, 0),
        ];
        let moved: Vec<&str> = gap.moved(&after).iter().map(|r| r.rid.as_str()).collect();
        assert_eq!(moved, ["d", "b", "e"]);
        assert_eq!((gap.since("b"), gap.since("d")), (Some(10), None));
    }
}
