//! What each native Teams call did, one text file a call, for its user to copy
//! from the settings ("Copy call report") when a call went wrong.
//!
//! A line only takes this file's own words and numbers ([`Fact`]), so that no
//! name, account, chat, address, link or key can reach a report meant to be sent.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use rv_provider::rest::RestError;
use rv_voice_protocol::{MediaPath, MediaSample, Picture};
use tokio::time::Instant;

/// How many calls are kept.
const KEPT: usize = 50;
/// Past this size a call's samples are no longer written; its steps still are.
const SAMPLES_CAP: usize = 200 * 1024;
/// How much a report takes, the newest calls first.
const REPORT_CAP: usize = 256 * 1024;

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Where the records go; until then a call leaves none.
pub(crate) fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Outgoing,
    Incoming,
}

/// What a line may say besides its step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    Word(&'static str),
    Count(&'static str, i64),
    Size(u32, u32),
}

impl std::fmt::Display for Fact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fact::Word(word) => f.write_str(word),
            Fact::Count(name, count) => write!(f, "{name}={count}"),
            Fact::Size(width, height) => write!(f, "{width}x{height}"),
        }
    }
}

/// The reasons and codes other parts name with a string; any other is not repeated.
const KNOWN: &[&str] = &[
    "attribute_failed",
    "answered_elsewhere",
    "at_capacity",
    "busy",
    "camera_ended",
    "camera_unavailable",
    "cancelled",
    "client_initiated",
    "connect_failed",
    "connection_closed",
    "connection_failed",
    "connection_lost",
    "declined",
    "device_lost",
    "device_not_found",
    "duplicate_identity",
    "left",
    "media_refused",
    "meeting_ended",
    "microphone_unavailable",
    "no_answer",
    "not_allowed",
    "not_found",
    "other",
    "refused",
    "remote_ended",
    "transferred",
    "transfer_unknown",
    "removed",
    "screen_blank",
    "screen_cancelled",
    "screen_ended",
    "screen_unavailable",
    "screen_unchosen",
    "sidecar_exited",
    "speakers_unavailable",
    "stopped ringing",
    "teams_signalling",
    "terminated",
    "timed_out",
    "transport_replaced",
    "unavailable",
    "video_declined",
    "voice_sidecar_exited",
    "voice_sidecar_failed",
    "voice_sidecar_incompatible",
    "voice_timeout",
    "voice_unavailable",
    "call: an offer without audio",
    "call: attach answered nothing",
    "call: no acceptance link",
    "call: no answer",
    "call: no call runs in this chat",
    "call: no offer",
    "call: no offer to answer",
    "call: nobody to ring here",
    "call: nothing rings here",
    "call: socket not registered",
    "call: the meeting's conversation has no controller",
    "call: this meeting names no organizer",
];

const UNLISTED: &str = "unlisted";

/// `word` when it is one of [`KNOWN`].
pub(crate) fn known(word: &str) -> &'static str {
    KNOWN.iter().find(|known| **known == word).copied().unwrap_or(UNLISTED)
}

/// How a request went: its HTTP status, never what the service said.
pub(crate) fn outcome<T>(answer: &Result<T, RestError>) -> Fact {
    match answer {
        Ok(_) => Fact::Word("ok"),
        Err(e) if e.status == 0 => Fact::Word("no response"),
        // This client's own refusals, and answers it could not read.
        Err(e) if e.status == 200 => Fact::Word(match known(&e.message) {
            UNLISTED => "unreadable",
            said => said,
        }),
        Err(e) => Fact::Count("status", e.status.into()),
    }
}

/// Who ended a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// The person here.
    User,
    /// This app gave up.
    App,
    /// The media engine.
    Engine,
    /// Teams, or whoever is on the other side.
    Teams,
}

#[derive(Debug, Default)]
struct State {
    over: bool,
    written: usize,
    /// The last facts of each step noted only when they change.
    held: HashMap<&'static str, Vec<Fact>>,
}

#[derive(Debug)]
struct Inner {
    started: Instant,
    path: Option<PathBuf>,
    state: Mutex<State>,
}

/// One call's record, from its first step to its end.
#[derive(Debug, Clone)]
pub struct CallRecord(Arc<Inner>);

/// The records' files, oldest first.
fn files(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "txt"))
        .collect();
    files.sort();
    files
}

impl CallRecord {
    pub fn begin(direction: Direction) -> Self {
        Self::begin_in(DIR.get().map(PathBuf::as_path), direction)
    }

    fn begin_in(dir: Option<&std::path::Path>, direction: Direction) -> Self {
        let now = chrono::Utc::now();
        let id = format!("{:08x}", fastrand::u32(..));
        let path = dir.and_then(|dir| {
            std::fs::create_dir_all(dir).ok()?;
            let kept = files(dir);
            for old in &kept[..kept.len().saturating_sub(KEPT - 1)] {
                let _ = std::fs::remove_file(old);
            }
            Some(dir.join(format!("{:013}-{id}.txt", now.timestamp_millis())))
        });
        let record = CallRecord(Arc::new(Inner { started: Instant::now(), path, state: Mutex::default() }));
        let direction = match direction {
            Direction::Outgoing => "outgoing",
            Direction::Incoming => "incoming",
        };
        record.write(&format!(
            "call {id}, {direction}, {}, rocket-vibe {} {}\n",
            now.format("%Y-%m-%d %H:%M:%S UTC"),
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
        ));
        record
    }

    fn write(&self, line: &str) {
        let Some(path) = &self.0.path else { return };
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = file.write_all(line.as_bytes());
        }
        self.0.state.lock().unwrap().written += line.len();
    }

    fn line(&self, step: &str, facts: &[Fact]) {
        let mut line = format!("{:9.3} {step}", self.0.started.elapsed().as_secs_f64());
        for (i, fact) in facts.iter().enumerate() {
            line.push_str(if i == 0 { ": " } else { ", " });
            line.push_str(&fact.to_string());
        }
        line.push('\n');
        self.write(&line);
    }

    pub fn step(&self, step: &'static str, facts: &[Fact]) {
        if !self.0.state.lock().unwrap().over {
            self.line(step, facts);
        }
    }

    /// A step that repeats all along the call: noted when it goes otherwise than
    /// the last time.
    pub fn held(&self, step: &'static str, facts: &[Fact]) {
        let changed = {
            let mut state = self.0.state.lock().unwrap();
            !state.over && state.held.insert(step, facts.to_vec()).as_deref() != Some(facts)
        };
        if changed {
            self.line(step, facts);
        }
    }

    /// What the media did over the last seconds, `muted` the microphone here.
    pub(crate) fn sample(&self, sample: &MediaSample, muted: bool) {
        if let Some(MediaPath { local, remote, transport }) = &sample.path {
            let facts = [Fact::Word(local.as_str()), Fact::Word(remote.as_str()), Fact::Word(transport.as_str())];
            self.held("media path, here to there", &facts);
        }
        {
            let state = self.0.state.lock().unwrap();
            if state.over || state.written > SAMPLES_CAP {
                return;
            }
        }
        let mut facts = vec![
            Fact::Count("sent", count(sample.sent)),
            Fact::Count("received", count(sample.received)),
            Fact::Count("lost", sample.lost),
        ];
        facts.extend(sample.round_trip_ms.map(|ms| Fact::Count("round_trip_ms", ms.into())));
        facts.push(Fact::Word(match (muted, sample.microphone_silent) {
            (true, _) => "microphone muted",
            (false, true) => "microphone silent",
            (false, false) => "microphone heard",
        }));
        facts.push(Fact::Word(if sample.sound_silent { "sound silent" } else { "sound heard" }));
        self.line("media", &facts);
        for (step, picture) in
            [("own share sent", sample.screen_sent), ("their share received", sample.screen_received)]
        {
            if let Some(Picture { width, height, rate }) = picture {
                self.line(step, &[Fact::Size(width, height), Fact::Count("rate", rate.into())]);
            }
        }
    }

    /// The last line: only the first end counts. `codes` are Teams' own.
    pub fn end(&self, by: By, reason: &str, codes: Option<(i64, i64)>) {
        if std::mem::replace(&mut self.0.state.lock().unwrap().over, true) {
            return;
        }
        let by = match by {
            By::User => "by the user",
            By::App => "by the app",
            By::Engine => "by the media engine",
            By::Teams => "by Teams",
        };
        let mut facts = vec![Fact::Word(by), Fact::Word(known(reason))];
        if let Some((code, sub_code)) = codes {
            facts.extend([Fact::Count("code", code), Fact::Count("sub_code", sub_code)]);
        }
        self.line("end", &facts);
    }

    /// What was written so far.
    pub fn text(&self) -> String {
        self.0.path.as_ref().and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default()
    }
}

fn count(n: u64) -> i64 {
    n.try_into().unwrap_or(i64::MAX)
}

/// The candidates of an SDP by type and transport, with no address.
pub(crate) fn candidates(sdp: &str) -> Vec<Fact> {
    const KINDS: [(&str, &str, &str); 8] = [
        ("host", "udp", "host/udp"),
        ("host", "tcp", "host/tcp"),
        ("srflx", "udp", "srflx/udp"),
        ("srflx", "tcp", "srflx/tcp"),
        ("prflx", "udp", "prflx/udp"),
        ("prflx", "tcp", "prflx/tcp"),
        ("relay", "udp", "relay/udp"),
        ("relay", "tcp", "relay/tcp"),
    ];
    let mut counts = [0; KINDS.len()];
    for line in sdp.lines() {
        let Some(candidate) = line.strip_prefix("a=candidate:") else { continue };
        let fields: Vec<&str> = candidate.split_whitespace().collect();
        let (Some(transport), Some(kind)) = (fields.get(2), fields.get(7)) else { continue };
        if let Some(i) = KINDS.iter().position(|(k, t, _)| k == kind && transport.eq_ignore_ascii_case(t)) {
            counts[i] += 1;
        }
    }
    let found: Vec<Fact> =
        KINDS.iter().zip(counts).filter(|(_, n)| *n > 0).map(|((.., name), n)| Fact::Count(name, n)).collect();
    if found.is_empty() { vec![Fact::Word("none")] } else { found }
}

/// The calls kept here, the newest first, as text to send; `None` without any.
pub fn report() -> Option<String> {
    report_of(DIR.get()?)
}

fn report_of(dir: &std::path::Path) -> Option<String> {
    let mut report = String::new();
    for path in files(dir).into_iter().rev() {
        let Ok(call) = std::fs::read_to_string(path) else { continue };
        if !report.is_empty() {
            if report.len() + call.len() >= REPORT_CAP {
                break;
            }
            report.push('\n');
        }
        report.push_str(&call);
    }
    (!report.is_empty()).then_some(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rv_voice_protocol::{CandidateKind, Transport};
    use std::time::Duration;

    const NAME: &str = "Zed Quill";
    const PASSWORD: &str = "hunter2hunter2hunter2hu";

    #[tokio::test(start_paused = true)]
    async fn a_call_is_told_step_by_step_and_names_nobody() {
        let dir = tempfile::tempdir().unwrap();
        let record = CallRecord::begin_in(Some(dir.path()), Direction::Outgoing);
        let after = |seconds: u64| tokio::time::advance(Duration::from_secs(seconds));
        let refused = |status, message: &str| {
            Err::<(), _>(RestError { status, message: message.to_owned(), ..RestError::incomplete("") })
        };
        record.step("rings", &[Fact::Word("1:1")]);
        record.step("relays", &[Fact::Count("obtained", 3)]);
        let sdp = format!(
            "a=ice-pwd:{PASSWORD}\r\na=candidate:1 1 udp 21 203.0.113.9 50000 typ host\r\n\
             a=candidate:2 1 tcp 20 203.0.113.9 9 typ host tcptype active\r\n\
             a=candidate:3 1 UDP 19 203.0.113.9 50002 typ relay raddr 203.0.113.9 rport 1\r\n"
        );
        record.step("candidates gathered", &candidates(&sdp));
        record.step("call request", &[outcome(&Ok(()))]);
        after(2).await;
        record.step("progress", &[Fact::Word("ringing")]);
        after(4).await;
        record.step("picked up", &[]);
        record.step("acknowledgement", &[outcome(&refused(403, "4:+15550100 Bearer secret-bearer"))]);
        record.step(
            "call leg",
            &[outcome(&refused(0, "https://teams.example/8:orgid:00000000-0000-4000-8000-0000000000bb"))],
        );
        after(4).await;
        let sample = MediaSample {
            sent: 500,
            received: 498,
            lost: 2,
            round_trip_ms: Some(34),
            sound_silent: true,
            path: Some(MediaPath {
                local: CandidateKind::Relay,
                remote: CandidateKind::Host,
                transport: Transport::Tls,
            }),
            screen_received: Some(Picture { width: 1920, height: 1080, rate: 15 }),
            ..MediaSample::default()
        };
        record.sample(&sample, false);
        record.held("lease", &[Fact::Word("ok")]);
        record.held("lease", &[Fact::Word("ok")]);
        after(20).await;
        record.step("socket", &[Fact::Word("lost")]);
        after(1).await;
        record.step("media connection", &[Fact::Word("disconnected")]);
        after(3).await;
        record.step("address", &[Fact::Word("changed")]);
        after(6).await;
        record.step("media connection", &[Fact::Word("connected")]);
        after(55).await;
        record.end(By::Teams, NAME, Some((0, 5001)));
        record.end(By::User, "left", None);
        record.step("socket", &[Fact::Word("back")]);

        let text = record.text();
        let (header, steps) = text.split_once('\n').unwrap();
        assert!(header.contains(", outgoing, ") && header.contains(env!("CARGO_PKG_VERSION")), "{header}");
        assert_eq!(
            steps,
            "    0.000 rings: 1:1\n    \
             0.000 relays: obtained=3\n    \
             0.000 candidates gathered: host/udp=1, host/tcp=1, relay/udp=1\n    \
             0.000 call request: ok\n    \
             2.000 progress: ringing\n    \
             6.000 picked up\n    \
             6.000 acknowledgement: status=403\n    \
             6.000 call leg: no response\n   \
             10.000 media path, here to there: relay, host, tls\n   \
             10.000 media: sent=500, received=498, lost=2, round_trip_ms=34, microphone heard, sound silent\n   \
             10.000 their share received: 1920x1080, rate=15\n   \
             10.000 lease: ok\n   \
             30.000 socket: lost\n   \
             31.000 media connection: disconnected\n   \
             34.000 address: changed\n   \
             40.000 media connection: connected\n   \
             95.000 end: by Teams, unlisted, code=0, sub_code=5001\n"
        );
        for private in [NAME, PASSWORD, "orgid", "15550100", "203.0.113.9", "secret-bearer", "https://"] {
            assert!(!text.contains(private), "{private} in {text}");
        }
    }

    #[tokio::test]
    async fn the_last_calls_are_kept_and_reported_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(report_of(dir.path()), None);
        for call in 0..KEPT + 3 {
            std::fs::write(dir.path().join(format!("{call:013}-old.txt")), format!("call {call}\n")).unwrap();
        }
        let newest = CallRecord::begin_in(Some(dir.path()), Direction::Incoming);
        assert_eq!(files(dir.path()).len(), KEPT);
        let report = report_of(dir.path()).unwrap();
        assert!(report.starts_with(&newest.text()), "{report}");
        assert!(report.ends_with("\ncall 4\n"), "{report}");

        std::fs::write(dir.path().join("0000000000100-long.txt"), "x".repeat(REPORT_CAP)).unwrap();
        assert_eq!(report_of(dir.path()).unwrap(), newest.text(), "a whole call or none of it");
    }

    #[tokio::test]
    async fn a_long_call_keeps_its_steps_once_its_samples_stop() {
        let dir = tempfile::tempdir().unwrap();
        let record = CallRecord::begin_in(Some(dir.path()), Direction::Outgoing);
        record.0.state.lock().unwrap().written = SAMPLES_CAP + 1;
        record.sample(&MediaSample::default(), true);
        record.end(By::User, "left", None);
        assert!(!record.text().contains("media:"));
        assert!(record.text().ends_with("end: by the user, left\n"));
    }
}
