//! A Teams group call's data channel (brain/architecture/native-calls.md): its
//! media server sends a video only on a section this side asked for it by
//! name. Each message is a frame, or several: `0x1` and the header's remaining
//! length on 12 bits, a kind (18 for the JSON this side speaks, with `0x80` on
//! a message's first frame), the frame's number, how many more the message
//! takes, the sender's stream id, the receivers' count and stream ids, `0x01`
//! (all big-endian), then a JSON array.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use tokio::time::{Duration, Instant};

use crate::sdp::{Label, VideoSlot};

/// The label the web client gives the channel.
pub const LABEL: &str = "main-channel";

/// The media server's own address on the channel.
const SERVER: u32 = 0xffff_fffc;
const JSON: u8 = 18;
const FIRST: u8 = 0x80;

/// The waits before a shared screen no picture came of is asked for again, the
/// last one for good.
const AGAIN: [Duration; 4] =
    [Duration::from_secs(2), Duration::from_secs(4), Duration::from_secs(8), Duration::from_secs(15)];
/// How long packets may come without a picture before a shared screen counts as frozen.
const FROZEN: Duration = Duration::from_secs(5);
/// How long the pictures of the screen shown before may still come.
const TRAILING: Duration = Duration::from_secs(1);
/// Complete pictures of this side's screen go out no closer than this.
const COMPLETE: Duration = Duration::from_millis(500);

/// This side of the channel: its address (the data section's stream id) and the
/// counters its messages carry.
#[derive(Debug, Clone)]
pub struct Channel {
    address: u32,
    sent: u16,
    requests: u32,
}

impl Channel {
    pub fn new(address: u32) -> Self {
        Channel { address, sent: 0, requests: 0 }
    }

    fn frame(&mut self, message: Value) -> Vec<u8> {
        let mut out = vec![0x10, 0x0f, FIRST | JSON];
        out.extend_from_slice(&self.sent.to_be_bytes());
        out.push(0);
        out.extend_from_slice(&self.address.to_be_bytes());
        out.push(1);
        out.extend_from_slice(&SERVER.to_be_bytes());
        out.push(1);
        out.extend_from_slice(json!([message]).to_string().as_bytes());
        self.sent = self.sent.wrapping_add(1);
        out
    }

    /// The first message, with what this side takes and sends.
    pub fn syn(&mut self) -> Vec<u8> {
        self.frame(json!({
            "type": "syn",
            "client_capabilities": ["dsh", "bwe", "sr", "ssbwe", "leave", "vdclc", "heartbeat"],
        }))
    }

    /// Sent every second, as the server sends its own.
    pub fn heartbeat(&mut self) -> Vec<u8> {
        self.frame(json!({"type": "heartbeat", "state": 0}))
    }

    /// Asks for `source` (a roster's stream id) on the section of `stream`, or
    /// for nothing there with `None`: the request, numbered on from the last.
    pub fn request(&mut self, stream: u32, source: Option<i64>, _screen: bool) -> Value {
        self.requests += 1;
        let format = json!({"max-fs": 8160, "max-mbps": 244800, "max-fps": 3000, "profile-level-id": "64001f"});
        json!({
            "sequenceNumber": self.requests,
            "controlInfo": {"sourceId": source.unwrap_or(-1), "streamMsid": stream, "fmtParams": [format]},
        })
    }

    /// A [`Channel::request`] as the data channel carries it.
    pub fn subscribe(&mut self, stream: u32, source: Option<i64>, screen: bool) -> Vec<u8> {
        let request = self.request(stream, source, screen);
        self.sr(request)
    }

    /// A request made already, framed for the data channel.
    pub fn sr(&mut self, request: Value) -> Vec<u8> {
        self.frame(json!({"type": "sr", "controlVideoStreaming": request}))
    }
}

/// The JSON messages of one frame; none for a frame of another kind, or a part.
pub fn messages(frame: &[u8]) -> Vec<Value> {
    Inbox::default().take(frame)
}

/// The server's messages put together from their frames.
#[derive(Debug, Default)]
pub struct Inbox {
    body: Vec<u8>,
    /// The number of the frame that goes on with `body`.
    next: Option<u16>,
}

impl Inbox {
    /// The JSON messages `frame` completes; none for a frame of another kind.
    pub fn take(&mut self, frame: &[u8]) -> Vec<Value> {
        let [head, length, kind, high, low, more, ..] = *frame else { return Vec::new() };
        if head >> 4 != 1 || kind & !FIRST != JSON {
            return Vec::new();
        }
        let start = (usize::from(head & 0xf) << 8 | usize::from(length)) + 1;
        let number = u16::from_be_bytes([high, low]);
        if kind & FIRST != 0 {
            self.body.clear();
        } else if self.next != Some(number) {
            self.next = None;
            return Vec::new();
        }
        self.body.extend_from_slice(frame.get(start..).unwrap_or_default());
        self.next = (more > 0).then(|| number.wrapping_add(1));
        if more > 0 {
            return Vec::new();
        }
        serde_json::from_slice(&std::mem::take(&mut self.body)).unwrap_or_default()
    }
}

/// What the media server takes of a video this side sends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Wish {
    /// Squares of 16 pixels a side in a picture; none at all is a pause, as of the others.
    pub blocks: Option<u32>,
    /// Pictures a second.
    pub rate: Option<u32>,
    /// Kilobits a second.
    pub bits: Option<u32>,
    /// A complete picture, now.
    pub fresh: bool,
}

impl Wish {
    /// From `max-fs=3600;KeyFrame=1`, or an object of the same names.
    fn read(format: &Value) -> Wish {
        let value = |name: &str| -> Option<f64> {
            let named = match format {
                Value::String(text) => text.split(';').find_map(|pair| {
                    let (key, value) = pair.split_once('=')?;
                    (key.trim() == name).then(|| value.trim().parse().ok())?
                }),
                _ => crate::calling::decimal(format.get(name)),
            };
            named.filter(|value: &f64| *value >= 0.0)
        };
        let whole = |value: f64| if value > 0.0 { value.max(1.0) as u32 } else { 0 };
        let blocks = value("max-fs").map(whole);
        let paced = value("max-mbps").zip(blocks).filter(|(pace, blocks)| *pace > 0.0 && *blocks > 0);
        let rate = [value("max-fps").map(|hundredths| hundredths / 100.0), paced.map(|(p, b)| p / f64::from(b))];
        Wish {
            blocks,
            rate: rate.into_iter().flatten().map(whole).min(),
            bits: value("max-br").map(whole),
            fresh: value("KeyFrame").is_some_and(|on| on > 0.0),
        }
    }

    fn of(entry: &Value) -> Option<(i64, Wish)> {
        let layers = ["fmtParams", "fmtParamsList"].into_iter().filter_map(|name| entry.get(name));
        let layers = layers.flat_map(|one| one.as_array().map_or(std::slice::from_ref(one), Vec::as_slice));
        let layers: Vec<Wish> = layers.map(Wish::read).collect();
        let largest = layers.iter().max_by_key(|layer| layer.blocks.unwrap_or(u32::MAX)).copied().unwrap_or_default();
        let fresh = layers.iter().any(|layer| layer.fresh);
        Some((entry.get("sourceId")?.as_i64()?, Wish { fresh, ..largest }))
    }

    /// Those of a data channel's message or of a push's `controlVideoStreaming`,
    /// each with the stream id the server gave the video.
    pub fn all(message: &Value) -> Vec<(i64, Wish)> {
        match message.get("controlInfo") {
            Some(Value::Array(entries)) => entries.iter().filter_map(Wish::of).collect(),
            Some(entry) => Wish::of(entry).into_iter().collect(),
            None => Wish::of(message).into_iter().collect(),
        }
    }

    fn pauses(self) -> bool {
        [self.blocks, self.rate, self.bits].contains(&Some(0))
    }
}

/// The server's wishes of this side's shared screen: each told to the engine
/// once, however often it comes, and complete pictures kept apart.
#[derive(Debug, Default)]
pub struct Wished {
    /// The last push's number; the data channel's messages have none.
    sequence: Option<i64>,
    last: Option<Wish>,
    complete: Option<Instant>,
    owed: bool,
}

impl Wished {
    /// What the engine is to be told now of a `wish`.
    pub fn hear(&mut self, sequence: Option<i64>, wish: Wish, now: Instant) -> Option<Wish> {
        if sequence.is_some() {
            if sequence <= self.sequence {
                return None;
            }
            self.sequence = sequence;
        }
        let ceiling = Wish { fresh: false, ..wish };
        let changed = self.last.replace(ceiling) != Some(ceiling);
        if ceiling.pauses() {
            self.owed = false;
            return changed.then_some(ceiling);
        }
        if !changed && !wish.fresh {
            return None;
        }
        if self.complete.is_none_or(|at| now - at >= COMPLETE) {
            return Some(self.completes(now, ceiling));
        }
        self.owed |= changed || sequence.is_some();
        changed.then_some(ceiling)
    }

    fn completes(&mut self, now: Instant, ceiling: Wish) -> Wish {
        self.complete = Some(now);
        self.owed = false;
        Wish { fresh: true, ..ceiling }
    }

    /// When a complete picture put off is to go.
    pub fn at(&self) -> Option<Instant> {
        self.complete.filter(|_| self.owed).map(|at| at + COMPLETE)
    }

    pub fn due(&mut self, now: Instant) -> Option<Wish> {
        self.at().filter(|at| *at <= now)?;
        Some(self.completes(now, self.last?))
    }

    /// The share ended: the next one's first wish counts as new.
    pub fn over(&mut self) {
        *self = Wished { sequence: self.sequence, ..Wished::default() };
    }
}

/// A video someone in the call sends, by the roster's stream id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: i64,
    pub screen: bool,
    /// Whether it sends now.
    pub live: bool,
}

/// Which video goes on which of this side's sections.
#[derive(Debug, Clone, Default)]
pub struct Routing {
    /// The source on each section, by the section's stream id, and whose it is.
    routed: BTreeMap<u32, (i64, String)>,
    /// The screens shared now, the newest last.
    screens: Vec<i64>,
}

impl Routing {
    /// The requests that bring `sources` (by whose they are) onto `slots`: a
    /// source that stopped leaves its section, a new one takes a free section of
    /// its kind, in order. Cameras past the free sections are not shown; of the
    /// screens, the newest are.
    pub fn plan(
        &mut self,
        slots: &[VideoSlot],
        sources: &BTreeMap<String, Vec<Source>>,
    ) -> Vec<(u32, Option<i64>, bool)> {
        let live: Vec<(&String, &Source)> =
            sources.iter().flat_map(|(who, list)| list.iter().filter(|s| s.live).map(move |s| (who, s))).collect();
        let shared: Vec<i64> = live.iter().filter(|(_, s)| s.screen).map(|(_, s)| s.id).collect();
        self.screens.retain(|id| shared.contains(id));
        let new: Vec<i64> = shared.into_iter().filter(|id| !self.screens.contains(id)).collect();
        self.screens.extend(new);
        let room = slots.iter().filter(|s| s.label == Label::Screen).count();
        let older = &self.screens[..self.screens.len().saturating_sub(room)];
        let live: Vec<(&String, &Source)> = live.into_iter().filter(|(_, s)| !older.contains(&s.id)).collect();
        let mut requests = Vec::new();
        let ids: Vec<u32> = self.routed.keys().copied().collect();
        for id in ids {
            let (source, member) = &self.routed[&id];
            let slot = slots.iter().find(|s| s.stream_id == id);
            if !slot.is_some_and(|slot| {
                live.iter()
                    .any(|(who, s)| *who == member && s.id == *source && s.screen == (slot.label == Label::Screen))
            }) {
                self.routed.remove(&id);
                if let Some(slot) = slot {
                    requests.push((id, None, slot.label == Label::Screen));
                }
            }
        }
        for (who, source) in live {
            if self.routed.values().any(|(id, _)| *id == source.id) {
                continue;
            }
            let label = if source.screen { Label::Screen } else { Label::Camera };
            let Some(slot) = slots.iter().find(|s| s.label == label && !self.routed.contains_key(&s.stream_id)) else {
                continue;
            };
            self.routed.insert(slot.stream_id, (source.id, who.clone()));
            requests.push((slot.stream_id, Some(source.id), source.screen));
        }
        requests
    }

    /// The requests for the screens shown, made anew.
    pub fn screens(&self, slots: &[VideoSlot]) -> Vec<(u32, Option<i64>, bool)> {
        let screens = slots.iter().filter(|slot| slot.label == Label::Screen);
        screens.filter_map(|slot| Some((slot.stream_id, Some(self.routed.get(&slot.stream_id)?.0), true))).collect()
    }

    /// Whose video each section shows: its stream on this side, whose, and
    /// whether it is a screen.
    pub fn shown(&self, slots: &[VideoSlot]) -> Vec<(String, String, bool)> {
        slots
            .iter()
            .filter_map(|slot| {
                let (_, who) = self.routed.get(&slot.stream_id)?;
                Some((slot.stream.clone(), who.clone(), slot.label == Label::Screen))
            })
            .collect()
    }
}

/// What came of the shared screen shown, counted since its connection opened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Received {
    pub pictures: u64,
    pub packets: u64,
}

/// A shared screen asked of the media server, which may lose the request or
/// stop sending: asked for again until its pictures come, and when they freeze.
#[derive(Debug, Clone)]
pub struct Watch {
    asked: usize,
    at: Option<Instant>,
    /// Until then, what comes may be the screen shown before.
    from: Instant,
    last: Received,
    plays: bool,
    starving: Option<Instant>,
}

impl Watch {
    /// The screen was just asked for; `last` is what came on its section until
    /// now, `after` whether of another screen.
    pub fn new(last: Received, after: bool, now: Instant) -> Self {
        let from = if after { now + TRAILING } else { now };
        let mut watch = Watch { asked: 0, at: None, from, last, plays: false, starving: None };
        watch.asks(now);
        watch
    }

    fn asks(&mut self, now: Instant) {
        self.at = Some(now + AGAIN[self.asked.min(AGAIN.len() - 1)]);
        self.asked += 1;
    }

    /// When the screen is to be asked for again.
    pub fn at(&self) -> Option<Instant> {
        self.at
    }

    /// Whether the screen is to be asked for again now.
    pub fn due(&mut self, now: Instant) -> bool {
        let due = self.at.is_some_and(|at| at <= now);
        if due {
            self.asks(now);
        }
        due
    }

    /// Told about every second what came so far.
    pub fn received(&mut self, told: Received, now: Instant) {
        let before = std::mem::replace(&mut self.last, told);
        if now < self.from {
            return;
        }
        // A new connection counts from zero again.
        let pictures =
            if told.pictures < before.pictures { told.pictures > 0 } else { told.pictures > before.pictures };
        if pictures {
            self.plays = true;
            self.at = None;
            self.asked = 0;
            self.starving = None;
        } else if told.packets == before.packets {
            // A still screen sends nothing.
            self.starving = None;
        } else if self.plays && now - *self.starving.get_or_insert(now) >= FROZEN {
            self.plays = false;
            self.starving = None;
            self.at = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(stream_id: u32, label: Label) -> VideoSlot {
        VideoSlot { stream_id, stream: format!("teams-{stream_id}"), label, mid: stream_id.to_string() }
    }

    #[test]
    fn meeting_screens_allow_thirty_full_hd_frames_per_second() {
        let mut channel = Channel::new(213);
        let request = channel.request(212, Some(425), true);
        let format = &request["controlInfo"]["fmtParams"][0];
        assert_eq!(format["max-fps"], 3000);
        assert_eq!(format["max-fs"], 8160);
        assert_eq!(format["max-mbps"], 8160 * 30);
    }

    #[test]
    fn a_request_is_framed_as_the_web_client_frames_it() {
        let mut channel = Channel::new(213);
        let syn = channel.syn();
        assert_eq!(&syn[..16], &[0x10, 0x0f, 0x92, 0, 0, 0, 0, 0, 0, 0xd5, 1, 0xff, 0xff, 0xff, 0xfc, 1]);
        assert_eq!(messages(&syn)[0]["type"], "syn");
        channel.heartbeat();
        let request = channel.subscribe(202, Some(415), false);
        assert_eq!(&request[3..6], &[0, 2, 0], "the frames are counted");
        let message = &messages(&request)[0];
        assert_eq!(message["type"], "sr");
        assert_eq!(message["controlVideoStreaming"]["sequenceNumber"], 1);
        assert_eq!(message["controlVideoStreaming"]["controlInfo"]["sourceId"], 415);
        assert_eq!(message["controlVideoStreaming"]["controlInfo"]["streamMsid"], 202);
        let stop = channel.subscribe(202, None, false);
        assert_eq!(messages(&stop)[0]["controlVideoStreaming"]["controlInfo"]["sourceId"], -1);
    }

    #[test]
    fn a_long_calls_frames_claim_no_other_to_follow() {
        let mut channel = Channel::new(213);
        let last = (0..=256).map(|_| channel.heartbeat()).last().unwrap();
        assert_eq!(&last[3..6], &[1, 0, 0]);
        assert_eq!(messages(&last)[0]["type"], "heartbeat");
    }

    #[test]
    fn a_message_in_several_frames_is_put_together() {
        let part = |kind: u8, number: u16, more: u8, body: &[u8]| {
            let mut frame = vec![0x10, 0x0f, kind];
            frame.extend_from_slice(&number.to_be_bytes());
            frame.extend_from_slice(&[more, 0xff, 0xff, 0xff, 0xfc, 1, 0, 0, 0, 0xd5, 1]);
            frame.extend_from_slice(body);
            frame
        };
        let (first, second, third) = (br#"[{"type":"#, br#""vdclc","#, br#""sourceId":7}]"#);
        let mut inbox = Inbox::default();
        assert!(inbox.take(&part(0x92, 0xffff, 2, first)).is_empty());
        assert!(inbox.take(&part(0x12, 0, 1, second)).is_empty());
        assert_eq!(inbox.take(&part(0x12, 1, 0, third)), [json!({"type": "vdclc", "sourceId": 7})]);
        inbox.take(&part(0x92, 2, 2, first));
        assert!(inbox.take(&part(0x12, 4, 0, third)).is_empty(), "one is missing");
        assert_eq!(inbox.take(&part(0x92, 5, 0, br#"[{"type":"bwe"}]"#)), [json!({"type": "bwe"})]);
    }

    #[test]
    fn a_wish_is_read_from_a_push_and_from_the_data_channel() {
        let format = "KeyFrame=1;max-fs=3600;max-fps=1500;max-mbps=54000;max-br=900;profile-level-id=42C02A";
        let pushed = json!({"sequenceNumber": 7, "controlInfo": [
            {"control": 0, "sourceId": 612, "fmtParams": format}, {"sourceId": 602, "fmtParams": "max-fs=0"}]});
        let whole = Wish { blocks: Some(3600), rate: Some(15), bits: Some(900), fresh: true };
        let paused = Wish { blocks: Some(0), ..Wish::default() };
        assert_eq!(Wish::all(&pushed), [(612, whole), (602, paused)]);
        let single = json!({"controlInfo": {"sourceId": 612, "fmtParams": {"max-fs": 3600, "max-fps": "3000.0"}}});
        let wish = Wish { blocks: Some(3600), rate: Some(30), ..Wish::default() };
        assert_eq!(Wish::all(&single), [(612, wish)]);
        let layers = json!({"type": "vdclc", "sourceId": 602, "fmtParamsList": [
            "max-fs=240;max-fps=750", "KeyFrame=1;max-fps=3000.000000;max-fs=920;max-mbps=13800;rid=1;ssrc=1234"]});
        let largest = Wish { blocks: Some(920), rate: Some(15), bits: None, fresh: true };
        assert_eq!(Wish::all(&layers), [(602, largest)]);
        assert!(Wish::all(&json!({"type": "vdclc", "fmtParamsList": [format]})).is_empty());
    }

    #[test]
    fn a_wish_is_told_once_and_complete_pictures_are_kept_apart() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let small = Wish { blocks: Some(3600), rate: Some(15), ..Wish::default() };
        let fresh = |wish: Wish| Wish { fresh: true, ..wish };
        let mut wished = Wished::default();
        assert_eq!(wished.hear(Some(7), fresh(small), at(0)), Some(fresh(small)));
        for ms in [100, 200] {
            assert_eq!(wished.hear(Some(7), fresh(small), at(ms)), None, "a copy of the push");
            assert_eq!(wished.hear(None, fresh(small), at(ms)), None, "the data channel's word of it");
        }
        assert_eq!((wished.at(), wished.hear(Some(6), Wish::default(), at(210))), (None, None), "a late one");
        assert_eq!(wished.hear(Some(8), fresh(small), at(300)), None, "someone else joins at once");
        assert_eq!((wished.due(at(400)), wished.at()), (None, Some(at(500))));
        assert_eq!((wished.due(at(500)), wished.at()), (Some(fresh(small)), None));
        assert_eq!(wished.hear(Some(9), small, at(2000)), None, "nothing new");
        let large = Wish { blocks: Some(8160), ..small };
        assert_eq!(wished.hear(Some(10), large, at(2000)), Some(fresh(large)), "another size");
        assert_eq!(wished.hear(Some(11), small, at(2100)), Some(small), "its complete picture waits");
        assert_eq!(wished.due(at(2500)), Some(fresh(small)));
        let none = Wish { blocks: Some(0), ..Wish::default() };
        assert_eq!(wished.hear(Some(12), fresh(none), at(4000)), Some(none));
        assert_eq!(wished.hear(Some(13), small, at(5000)), Some(fresh(small)), "wanted again");
        wished.over();
        assert_eq!(wished.hear(Some(14), small, at(5100)), Some(fresh(small)), "another share");
    }

    #[test]
    fn the_servers_frames_are_read_whatever_their_receivers() {
        let mut frame = vec![0x10, 0x13, 0x92, 0, 0x56, 0, 0xff, 0xff, 0xff, 0xfc, 2, 0, 0, 0, 0xd5, 0, 0, 1, 0xaa, 1];
        frame.extend_from_slice(br#"[{"history":[414,201],"type":"dsh"}]"#);
        assert_eq!(messages(&frame)[0]["type"], "dsh");
        let mut other = vec![0x10, 0x0f, 0x81, 0, 0, 0, 0, 0, 0, 0xd5, 1, 0, 0, 1, 0xaa, 1];
        other.extend_from_slice(b"{}");
        assert!(messages(&other).is_empty());
        assert!(messages(&[0x10]).is_empty());
    }

    #[test]
    fn a_live_video_takes_a_free_section_of_its_kind_and_leaves_it_when_it_stops() {
        let slots = [slot(202, Label::Camera), slot(203, Label::Camera), slot(212, Label::Screen)];
        let mut routing = Routing::default();
        let camera = |id, live| Source { id, screen: false, live };
        let screen = |id, live| Source { id, screen: true, live };
        let mut sources = BTreeMap::new();
        sources.insert("8:a".to_owned(), vec![camera(415, false), screen(425, false)]);
        assert!(routing.plan(&slots, &sources).is_empty());
        sources.insert("8:a".to_owned(), vec![camera(415, true), screen(425, true)]);
        assert_eq!(routing.plan(&slots, &sources), vec![(202, Some(415), false), (212, Some(425), true)]);
        assert!(routing.plan(&slots, &sources).is_empty(), "asked once");
        sources.insert("8:b".to_owned(), vec![camera(515, true)]);
        assert_eq!(routing.plan(&slots, &sources), vec![(203, Some(515), false)]);
        assert_eq!(
            routing.shown(&slots),
            vec![
                ("teams-202".to_owned(), "8:a".to_owned(), false),
                ("teams-203".to_owned(), "8:b".to_owned(), false),
                ("teams-212".to_owned(), "8:a".to_owned(), true),
            ]
        );
        sources.insert("8:a".to_owned(), vec![camera(415, false), screen(425, false)]);
        assert_eq!(routing.plan(&slots, &sources), vec![(202, None, false), (212, None, true)]);
        sources.remove("8:b");
        assert_eq!(routing.plan(&slots, &sources), vec![(203, None, false)]);
        assert!(routing.shown(&slots).is_empty());
    }

    #[test]
    fn the_newest_of_two_shared_screens_is_shown() {
        let slots = [slot(212, Label::Screen)];
        let mut routing = Routing::default();
        let screen = |id| vec![Source { id, screen: true, live: true }];
        let mut sources = BTreeMap::from([("8:b".to_owned(), screen(9))]);
        assert_eq!(routing.plan(&slots, &sources), vec![(212, Some(9), true)]);
        sources.insert("8:a".to_owned(), screen(12));
        assert_eq!(routing.plan(&slots, &sources), vec![(212, None, true), (212, Some(12), true)]);
        assert!(routing.plan(&slots, &sources).is_empty(), "and stays");
        sources.remove("8:a");
        assert_eq!(routing.plan(&slots, &sources), vec![(212, None, true), (212, Some(9), true)], "back to the first");
    }

    /// The seconds after `start` at which `watch` asks again, told `received` each second for 40 s.
    fn asks(mut watch: Watch, start: Instant, received: impl Fn(u64) -> (u64, u64)) -> Vec<u64> {
        (1..=40)
            .filter(|second| {
                let now = start + Duration::from_secs(*second);
                let (pictures, packets) = received(*second);
                watch.received(Received { pictures, packets }, now);
                watch.due(now)
            })
            .collect()
    }

    #[test]
    fn a_screen_is_asked_for_again_until_a_picture_comes() {
        let start = Instant::now();
        let watch = || Watch::new(Received::default(), false, start);
        assert_eq!(asks(watch(), start, |_| (0, 0)), [2, 6, 14, 29]);
        assert_eq!(asks(watch(), start, |_| (0, 7)), [2, 6, 14, 29], "packets alone show nothing");
        assert_eq!(asks(watch(), start, |s| (s.saturating_sub(7), s)), [2, 6]);
        assert!(asks(watch(), start, |s| (s, s)).is_empty());
    }

    #[test]
    fn a_frozen_screen_is_asked_for_again_and_a_still_one_is_not() {
        let start = Instant::now();
        let watch = || Watch::new(Received::default(), false, start);
        assert!(asks(watch(), start, |s| (s.min(3), s.min(3))).is_empty(), "nothing comes of a still screen");
        assert!(asks(watch(), start, |s| (s.div_ceil(3), s)).is_empty(), "a picture now and then");
        assert_eq!(asks(watch(), start, |s| (s.min(3), s))[..3], [9, 11, 15], "packets and no picture for 5 s");
    }

    #[test]
    fn the_former_sharers_last_pictures_do_not_count() {
        let start = Instant::now();
        let before = Received { pictures: 50, packets: 900 };
        let mut watch = Watch::new(before, true, start);
        watch.received(Received { pictures: 52, packets: 930 }, start + Duration::from_millis(500));
        assert!(watch.at().is_some());
        assert_eq!(asks(watch, start, |_| (52, 930)), [2, 6, 14, 29]);
        let moved = Watch::new(before, false, start);
        assert!(asks(moved, start, |s| (s, s)).is_empty(), "a new connection counts from zero");
    }
}
