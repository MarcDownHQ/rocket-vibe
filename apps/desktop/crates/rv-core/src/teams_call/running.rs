//! A Teams call once Teams took it: its pushes, its media's negotiations, who is
//! in it, and the call that takes its place when it is merged or transferred.

mod hold;
mod transfer;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rv_voice_protocol::{RemoteMember, RemoteVideo};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

use super::awake::IdleInhibitor;
use super::{
    Handover, Identity, Other, RINGING, Running, SETTLED, Step, debugging, follow_transfer, record_candidates, sending,
    sent, shape, take_call,
};
use crate::call_record::{By, CallRecord, Fact, outcome};
use crate::teams::calling::{self, CallEvent, LegLinks, Renewal, Source};
use crate::teams::datachannel::{self, Channel, Inbox, Received, Routing, Watch, Wish, Wished};
use crate::teams::sdp;
use crate::teams::sync::TeamsSync;
use crate::voice::{ConnectionState, Ended, LocalOffer, ShareEnd, VoiceController};
use rv_provider::rest::RestError;

const ROUTE_CHECK: Duration = Duration::from_secs(2);
/// How often a socket lost during a call is asked for again.
const REOPENED: Duration = Duration::from_secs(5);
/// How long a refused address waits before it is told again.
const TELL_AGAIN: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
];
/// How long Teams may take to answer an offer of this side's before it is taken back.
const ANSWER: Duration = Duration::from_secs(35);
/// How long an offer goes out again while Teams has another negotiation running
/// or answers nothing: its desktop client was seen refusing for 50 s.
const PATIENCE: Duration = Duration::from_secs(90);
/// The waits between those, the last one for good, after a short first one.
const AGAIN: [Duration; 4] =
    [Duration::from_secs(2), Duration::from_secs(4), Duration::from_secs(8), Duration::from_secs(10)];
/// Whose a video is when the call knows nobody by an id.
const SOMEONE: &str = "other";
const DESCRIPTION_CONFLICTS: u8 = 5;
const DESCRIPTION_WINDOW: Duration = Duration::from_secs(30);
/// How long a share may wait for the address it is announced at.
const ANNOUNCING: Duration = Duration::from_secs(5);
/// How long the roster may take to show a share Teams accepted: what it tells of
/// someone else's until then may be older than this side's.
const LISTING: Duration = Duration::from_secs(5);
/// How often each state of the microphone is told again: Teams ignores the first
/// told after a join.
const REPEATS: u8 = 2;

/// A signalling step's failure, said: the call may die of it much later.
fn report<T>(step: &'static str, answer: &Result<T, RestError>, record: &CallRecord) {
    record.step(step, &[outcome(answer)]);
    said(step, answer);
}

fn said<T>(step: &str, answer: &Result<T, RestError>) {
    match answer {
        Err(e) => eprintln!("Teams call: {step}: {}", e.message),
        Ok(_) if debugging() => eprintln!("teams call: {step} ok"),
        Ok(_) => {}
    }
}

/// Keeps the conversation's broker subscription, for as long as the call runs.
async fn hold_subscription(teams: Arc<TeamsSync>, chain: String, first: String, record: CallRecord) {
    let mut url = first.clone();
    let mut delay = 1;
    loop {
        let answer = teams.service.calling_poll(&url, &chain).await;
        record.held("lease", &[outcome(&answer)]);
        match answer {
            Ok(answer) => {
                delay = 1;
                if let Some(next) = calling::next_subscription(&answer) {
                    url = next;
                }
                if debugging() {
                    eprintln!("teams call: broker answered {}", shape(&answer, 6));
                    if let Some(message) = answer.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()) {
                        let inner = serde_json::from_str(message).unwrap_or(Value::Null);
                        eprintln!("teams call: broker message {}", shape(&inner, 6));
                    }
                }
            }
            Err(e) => {
                eprintln!("Teams call: broker: {}", e.message);
                if matches!(e.status, 404 | 410) {
                    url.clone_from(&first);
                }
                tokio::time::sleep(Duration::from_secs(delay)).await;
                delay = (delay * 2).min(5);
            }
        }
    }
}

/// `RV_CALL_DEBUG=1`: what Teams pushes on a call, without its content.
fn debug(envelope: &Value, event: &CallEvent) {
    if !debugging() {
        return;
    }
    let url = envelope.get("url").and_then(Value::as_str).unwrap_or("");
    let path = url.split("callAgent/").nth(1).and_then(|t| t.splitn(3, '/').nth(2)).unwrap_or("");
    let body = calling::pushed_body(envelope);
    let keys: Vec<&str> = body.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
    let kind = match event {
        CallEvent::Progress(_) => "progress",
        CallEvent::Accepted { .. } => "accepted",
        CallEvent::Ended(_) => "ended",
        CallEvent::Negotiation { .. } => "negotiation",
        CallEvent::Roster(_) => "roster",
        CallEvent::Rejected { .. } => "rejected",
        CallEvent::Relinked(_) => "relinked",
        CallEvent::Wishes { .. } => "wishes",
        CallEvent::Retargeted { .. } => "retargeted",
        CallEvent::Replaced(_) => "replaced",
        CallEvent::Transferred(_) => "transferred",
        CallEvent::NotComing => "not coming",
        CallEvent::Other => "other",
    };
    eprintln!("teams call: push {path} -> {kind} {keys:?}");
}

/// A group call's media server, spoken to on the data channel: which video it
/// sends on which section.
struct Group {
    channel: Channel,
    routing: Routing,
    /// What came of the others' shared screen, and the one asked for now.
    received: Received,
    watch: Option<Watch>,
    inbox: Inbox,
    /// What it takes of this side's own shared screen.
    wished: Wished,
}

/// What a group call told Teams this side sends.
#[derive(Default)]
struct Told {
    sent: sdp::Sending,
    wanted: sdp::Sending,
    retry: DescriptionRetry,
    request: u32,
    camera_described: bool,
    shares: u32,
}

#[derive(Default)]
struct DescriptionRetry {
    again: Option<Instant>,
    until: Option<Instant>,
    conflicts: u8,
    stopped: bool,
}

impl DescriptionRetry {
    fn expired(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now >= until)
    }

    fn refused(&mut self, status: u16, started: Instant, now: Instant) {
        match status {
            406 => {
                self.until.get_or_insert(started + DESCRIPTION_WINDOW);
            }
            491 => self.conflicts += 1,
            _ => self.stopped = true,
        }
        self.stopped |= self.conflicts >= DESCRIPTION_CONFLICTS || self.expired(now);
        self.again = Some(now + ROUTE_CHECK);
    }
}

/// The other side's screen sections a 1:1 call no longer shows: a share stopped
/// without a new offer, as the roster told it (its screen live, then not). A
/// roster that never told the share live says nothing of it, and a share
/// restarted takes a new section, as Teams never reuses a mid.
#[derive(Debug, Default)]
struct Retired(std::collections::BTreeSet<String>);

impl Retired {
    fn roster(&mut self, before: &[Source], after: &[Source], screens: impl IntoIterator<Item = String>) {
        match (shares(before), shares(after)) {
            (true, false) => self.0.extend(screens),
            (false, true) => self.0.clear(),
            _ => {}
        }
    }

    fn hides(&self, stream: &str) -> bool {
        self.0.contains(stream)
    }
}

fn shares(streams: &[Source]) -> bool {
    streams.iter().any(|s| s.screen && s.live)
}

/// This side's share as Teams knows it, to tell who gives way when someone else shares.
#[derive(Debug, Default)]
struct OwnShare {
    /// The roster shows it.
    listed: bool,
    /// The stream id the roster gives it.
    stream: Option<i64>,
    accepted: Option<Instant>,
}

impl OwnShare {
    /// Whether a share the roster tells of now is newer than this side's.
    fn precedes(&self) -> bool {
        self.listed || self.accepted.is_some_and(|at| at.elapsed() > LISTING)
    }
}

fn screen_streams(layout: &sdp::Layout) -> Vec<String> {
    sdp::remote_videos(layout).into_iter().filter(|(_, label)| *label == sdp::Label::Screen).map(|(s, _)| s).collect()
}

/// Whether the others were told this side's microphone is muted.
#[derive(Debug, Default)]
struct Microphone {
    told: Option<bool>,
    sequence: u32,
    repeats: u8,
    server_muted: bool,
    /// Muted here because someone else did: speaking again asks the service first.
    silenced: bool,
}

impl Microphone {
    /// The sequence number to tell `muted` under, when it is to be told now.
    fn tell(&mut self, muted: bool, repeat: bool) -> Option<u32> {
        if self.told != Some(muted) {
            self.told = Some(muted);
            self.repeats = REPEATS;
        } else if repeat && self.repeats > 0 {
            self.repeats -= 1;
        } else {
            return None;
        }
        self.sequence += 1;
        // The endpoint's metadata went out under the first one.
        Some(self.sequence + 1)
    }

    /// Whether the roster just told someone muted this side.
    fn silences(&mut self, server_muted: bool) -> bool {
        let silenced = server_muted && !self.server_muted;
        self.server_muted = server_muted;
        self.silenced |= silenced;
        silenced
    }
}

/// An offer of this side's that waits for its answer.
struct Offered {
    callback: String,
    at: Instant,
    renewal: Renewal,
    before: sdp::Sending,
}

/// An offer Teams did not take yet, since another negotiation runs.
#[derive(Default)]
struct Retry {
    since: Option<Instant>,
    waits: usize,
    at: Option<Instant>,
    /// Whether what goes out again restarts the connection, whatever this side sends.
    restarts: bool,
}

impl Retry {
    /// The offer made at `offered` was refused: whether it goes out again.
    fn refused(&mut self, offered: Instant, now: Instant) -> bool {
        let until = *self.since.get_or_insert(offered) + PATIENCE;
        if now >= until {
            *self = Retry::default();
            return false;
        }
        let wait = match self.waits {
            0 => Duration::from_millis(fastrand::u64(200..1500)),
            waits => AGAIN[(waits - 1).min(AGAIN.len() - 1)],
        };
        self.waits += 1;
        self.at = Some((now + wait).min(until));
        true
    }

    /// The other negotiation ended.
    fn way_free(&mut self) {
        self.waits = 0;
        self.at = None;
    }
}

/// What one of Teams' two sides of a call is still to be told.
#[derive(Default)]
struct Telling {
    at: Option<Instant>,
    failures: usize,
}

impl Telling {
    fn due() -> Self {
        Telling { at: Some(Instant::now()), failures: 0 }
    }

    fn is_due(&self) -> bool {
        self.at.is_some_and(|at| at <= Instant::now())
    }

    /// Told, or with nobody to tell; again later when it was refused.
    fn answered(&mut self, answer: Option<&Result<Value, RestError>>) {
        match answer {
            Some(Err(e)) if !matches!(e.status, 404 | 410) => {
                let wait = TELL_AGAIN[self.failures.min(TELL_AGAIN.len() - 1)];
                self.failures += 1;
                self.at = Some(Instant::now() + wait);
            }
            _ => *self = Telling::default(),
        }
    }
}

enum Upkeep {
    Keep(u64),
    Register(String, String),
    Notify(String),
    Renew,
}

/// The address this call is reached at, told to its leg and to its conversation.
#[derive(Default)]
struct Tellings {
    leg: Telling,
    conversation: Telling,
}

impl Tellings {
    fn at(&self) -> Option<Instant> {
        self.leg.at.into_iter().chain(self.conversation.at).min()
    }

    /// Nothing is told while the address itself is gone.
    fn hold(&mut self) {
        for telling in [&mut self.leg, &mut self.conversation] {
            telling.at = telling.at.map(|at| at.max(Instant::now() + ROUTE_CHECK));
        }
    }
}

/// Whose the other side's videos are in a call no media server carries: the
/// person listed, bots and recorders aside, else the one the call is with.
fn other_side(roster: &BTreeMap<String, Person>, other: Option<&Other>) -> String {
    let known = other.and_then(|other| other.mri.as_deref());
    let mut people = roster.keys().filter(|mri| !crate::teams::translate::bot(mri));
    match (people.next(), people.next()) {
        (Some(only), None) => only.clone(),
        (Some(first), Some(_)) => roster
            .keys()
            .find(|mri| known.is_some_and(|known| known.eq_ignore_ascii_case(mri)))
            .unwrap_or(first)
            .clone(),
        (None, _) => known.or(roster.keys().next().map(String::as_str)).unwrap_or(SOMEONE).to_owned(),
    }
}

struct Person {
    name: String,
    held: bool,
    muted: bool,
}

/// Why a call stopped, for the window, and whether Teams is still to be told.
struct Over {
    reason: Option<Cow<'static, str>>,
    leave: bool,
    by: By,
    /// Teams' own code and sub-code.
    codes: Option<(i64, i64)>,
}

impl Over {
    const LEFT: Over = Over { reason: None, leave: true, by: By::User, codes: None };
    const TRANSFERRED: Over = Over { reason: None, leave: false, by: By::Teams, codes: None };
    const REMOTE: Over = Over::by_teams(Cow::Borrowed("remote_ended"));
    const ELSEWHERE: Over = Over::by_teams(Cow::Borrowed("duplicate_identity"));
    const UNANSWERED: Over = Over::by_app("no_answer");
    const FAILED: Over = Over::by_app("connect_failed");

    const fn by_teams(reason: Cow<'static, str>) -> Over {
        Over { reason: Some(reason), leave: false, by: By::Teams, codes: None }
    }

    const fn by_app(reason: &'static str) -> Over {
        Over { reason: Some(Cow::Borrowed(reason)), leave: true, by: By::App, codes: None }
    }

    fn ended(end: calling::End, answered_at: Option<Instant>) -> Over {
        let reason = end.reason(answered_at.is_some());
        crate::voice::note(&format!(
            "Teams call ended: {}/{}, {reason}, answered_ms={:?}",
            end.code,
            end.sub_code,
            answered_at.map(|at| at.elapsed().as_millis())
        ));
        Over { codes: Some((end.code, end.sub_code)), ..Over::by_teams(reason.into()) }
    }

    /// The record's last line; a call `voice` ended by itself says why.
    fn note(&self, voice: &VoiceController, record: &CallRecord) {
        match (&self.reason, voice.snapshot().ended) {
            (Some(reason), _) => record.end(self.by, reason, self.codes),
            (None, Some(Ended::Failed(reason))) => record.end(By::Engine, &reason, None),
            (None, _) => record.end(self.by, "left", None),
        }
    }
}

struct Live<'a> {
    teams: &'a Arc<TeamsSync>,
    voice: &'a VoiceController,
    record: &'a CallRecord,
    identity: Identity,
    created: Value,
    test: bool,
    layout: sdp::Layout,
    answered: bool,
    answered_at: Arc<OnceLock<Instant>>,
    media_leg: Option<String>,
    leg: LegLinks,
    invited: usize,
    refused: usize,
    handover: Option<Handover>,
    /// The answer a ringing client prepared before its person picked up.
    early: Option<String>,
    lobby: bool,
    held_by_offer: bool,
    hold: tokio::sync::watch::Sender<hold::Context>,
    hold_bots: HashSet<String>,
    roster: BTreeMap<String, Person>,
    taken: calling::Roster,
    sources: BTreeMap<String, Vec<Source>>,
    retired: Retired,
    shown: Vec<RemoteVideo>,
    other: Option<Other>,
    members: Vec<RemoteMember>,
    /// Whether the roster showed this endpoint, then no longer; the leg says whether it is so.
    listed: bool,
    gone: Option<Over>,
    group: Option<Group>,
    told: Told,
    microphone: Microphone,
    /// The videos of this side Teams was last offered.
    agreed: sdp::Sending,
    own_share: OwnShare,
    /// When a share no address came to announce is given up.
    unannounced: Option<Instant>,
    offered: Option<Offered>,
    retry: Retry,
    telling: Tellings,
    acknowledged: Vec<String>,
    video_requests: tokio::task::JoinSet<()>,
    upkeep: tokio::task::JoinSet<(Upkeep, Result<Value, RestError>)>,
    keep: Option<Instant>,
    check_number: u64,
    keep_every: Duration,
    keep_failures: u32,
}

/// Runs a call Teams took until it ends, and those that take its place.
pub(super) async fn carry(
    teams: Arc<TeamsSync>,
    voice: VoiceController,
    running: Running,
    mut pushes: broadcast::Receiver<(Instant, Value)>,
    mut endings: broadcast::Receiver<(Instant, Value)>,
    record: CallRecord,
) {
    let mut awake = IdleInhibitor::start();
    let mut next = Some(running);
    while let Some(running) = next {
        next = drive(&teams, &voice, running, &mut pushes, &mut endings, &record, &mut awake).await;
    }
}

async fn drive(
    teams: &Arc<TeamsSync>,
    voice: &VoiceController,
    running: Running,
    pushes: &mut broadcast::Receiver<(Instant, Value)>,
    endings: &mut broadcast::Receiver<(Instant, Value)>,
    record: &CallRecord,
    awake: &mut IdleInhibitor,
) -> Option<Running> {
    let mut call = Live::new(teams, voice, record, running);
    // Teams' conversation holds this client through this long poll's 30 s lease.
    let broker = call.link("subscribe").map(|first| {
        let (teams, chain, record) = (teams.clone(), call.identity.chain.clone(), record.clone());
        tokio::spawn(async move { hold_subscription(teams, chain, first, record).await })
    });
    let endpoint = call.identity.endpoint.clone();
    let conversation = call.created.get("conversationController").and_then(Value::as_str).unwrap_or("").to_owned();
    let answered_at = call.answered_at.clone();
    let mut transfer =
        transfer::Session::new(pushes.resubscribe(), endpoint.clone(), conversation.clone(), answered_at.clone());
    let control = hold::drive(voice, teams, call.identity.clone(), call.hold.subscribe(), &mut transfer);
    let (over, mut next) = tokio::select! {
        over = Box::pin(control) => (over, None),
        result = run(&mut call, pushes) => result,
        over = interruption(voice, endings, &endpoint, &conversation, &answered_at) => (over, None),
    };
    let over = transfer.finish(voice, over);
    voice.hold_status(None, next.is_some() && voice.snapshot().local_hold);
    call.upkeep.abort_all();
    call.video_requests.abort_all();
    if let Some(broker) = broker {
        broker.abort();
    }
    if next.is_none() {
        awake.release();
        over.note(voice, record);
    }
    if let Some(reason) = over.reason {
        voice.remote_ended(&reason).await;
    }
    if over.leave
        && let Some(link) = call.link("leave")
    {
        let _ = call.post("leave", &link, &calling::leave_call(&call.identity.caller())).await;
    }
    match &mut next {
        Some(next) if next.handover.is_none() => next.handover = call.handover.take(),
        _ => call.hand_over(calling::TRANSFER_UNANSWERED).await,
    }
    next
}

fn peer_end(
    received: Instant,
    envelope: &Value,
    endpoint: &str,
    conversation: &str,
    answered_at: &OnceLock<Instant>,
) -> Option<Over> {
    if answered_at.get().is_some_and(|at| received.saturating_duration_since(*at) > SETTLED)
        && crate::teams::frames::conversation_over(envelope)
            .is_some_and(|over| calling::same_conversation(&over, conversation))
    {
        return Some(Over::REMOTE);
    }
    if calling::is_call_callback(envelope, endpoint)
        && let CallEvent::Ended(end) = calling::call_event(envelope)
    {
        return Some(Over::ended(end, answered_at.get().copied()));
    }
    None
}

async fn interruption(
    voice: &VoiceController,
    endings: &mut broadcast::Receiver<(Instant, Value)>,
    endpoint: &str,
    conversation: &str,
    answered_at: &OnceLock<Instant>,
) -> Over {
    let mut changes = voice.changes();
    loop {
        if voice.snapshot().ended.is_some() {
            return Over::LEFT;
        }
        tokio::select! {
            change = changes.recv() => {
                if matches!(change, Err(RecvError::Closed)) {
                    return Over::LEFT;
                }
            }
            push = endings.recv() => {
                let (received, envelope) = match push {
                    Ok(push) => push,
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return Over::LEFT,
                };
                if let Some(over) = peer_end(received, &envelope, endpoint, conversation, answered_at) {
                    return over;
                }
            }
        }
    }
}

async fn run(call: &mut Live<'_>, pushes: &mut broadcast::Receiver<(Instant, Value)>) -> (Over, Option<Running>) {
    let (teams, voice, record) = (call.teams, call.voice, call.record);
    let mut changes = voice.changes();
    let mut offers = voice.local_offers();
    let mut data = voice.data();
    let mut shared_screen = voice.shared_screen();
    let mut socket = teams.socket();
    if !*socket.borrow_and_update() {
        voice.signalling(false).await;
    }
    let mut reopened = Instant::now();
    let mut cut = false;
    let mut heartbeat = tokio::time::interval(Duration::from_secs(1));
    let mut check = tokio::time::interval(ROUTE_CHECK);
    check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    if call.layout.is_group() {
        voice.share_unsettled();
    }
    let attempt = voice.attempt();
    let conversation = call.created.get("conversationController").and_then(Value::as_str).unwrap_or("").to_owned();
    if voice.snapshot().ended.is_none() {
        voice.unless_left(attempt, call.start()).await;
    }
    let ringing = tokio::time::sleep(RINGING);
    tokio::pin!(ringing);
    let mut next = None;
    let over = loop {
        if let Some(over) = call.gone.take() {
            break over;
        }
        // Left while Teams was still answering the request, before `changes` was listened to.
        if voice.snapshot().ended.is_some() {
            break Over::LEFT;
        }
        call.offer_hold();
        let asks_again = call.asks_again();
        let completes = call.group.as_ref().and_then(|group| group.wished.at());
        tokio::select! {
            _ = &mut ringing, if !call.answered => break Over::UNANSWERED,
            change = changes.recv() => {
                if matches!(change, Err(RecvError::Closed)) || voice.snapshot().ended.is_some() {
                    break Over::LEFT;
                }
                let before = std::mem::replace(&mut cut, voice.snapshot().state == ConnectionState::Reconnecting);
                if cut && !before {
                    teams.prove_sockets();
                }
                call.tell().await;
                call.speak(false).await;
            }
            _ = check.tick() => {
                if !*socket.borrow() && reopened.elapsed() >= REOPENED {
                    reopened = Instant::now();
                    teams.reopen_sockets();
                }
                call.follow_route();
                call.offers_due().await;
                call.tell().await;
                call.speak(true).await;
            }
            () = tokio::time::sleep_until(call.retry.at.unwrap_or_else(Instant::now)), if call.retry.at.is_some() => {
                call.offers_due().await;
            }
            () = tokio::time::sleep_until(call.telling.at().unwrap_or_else(Instant::now)), if call.telling.at().is_some() => {
                call.tell_route();
            }
            () = tokio::time::sleep_until(call.unannounced.unwrap_or_else(Instant::now)), if call.unannounced.is_some() => {
                call.give_up_announcing().await;
            }
            () = tokio::time::sleep_until(call.keep.unwrap_or_else(Instant::now)), if call.keep.is_some() => {
                call.keep_alive();
            }
            Some(Ok((request, result))) = call.upkeep.join_next(), if !call.upkeep.is_empty() => {
                call.renewed(request, result);
            }
            _ = heartbeat.tick(), if call.group.is_some() => {
                if let Some(group) = &mut call.group {
                    voice.send_data(group.channel.heartbeat()).await;
                }
            }
            Ok(()) = shared_screen.changed(), if call.group.is_some() => {
                let (pictures, packets) = *shared_screen.borrow_and_update();
                call.watch(Received { pictures, packets });
            }
            () = tokio::time::sleep_until(asks_again.unwrap_or_else(Instant::now)), if asks_again.is_some() => {
                call.ask_again().await;
            }
            () = tokio::time::sleep_until(completes.unwrap_or_else(Instant::now)), if completes.is_some() => {
                call.complete_picture().await;
            }
            Ok(()) = socket.changed() => {
                let up = *socket.borrow_and_update();
                record.step("socket", &[Fact::Word(if up { "back" } else { "lost" })]);
                if up && !call.follow_route() {
                    call.keep_alive();
                }
                voice.signalling(up).await;
            }
            Ok(frame) = data.recv(), if call.group.is_some() => call.hear(&frame).await,
            Ok(()) = offers.changed(), if call.answered => {
                let made = offers.borrow_and_update().clone();
                if let Some(made) = made {
                    call.offer(made).await;
                }
            }
            push = pushes.recv() => {
                let (received, envelope) = match push {
                    Ok(envelope) => envelope,
                    Err(RecvError::Lagged(missed)) => {
                        eprintln!("Teams call: {missed} pushes missed");
                        record.step("pushes", &[Fact::Count("missed", missed as i64)]);
                        continue;
                    }
                    Err(RecvError::Closed) => break Over::LEFT,
                };
                // The push that follows an answer is not yet known to be 115 rather than 116.
                if call.answered_at.get().copied().is_some_and(|at| received.saturating_duration_since(at) > SETTLED)
                    && crate::teams::frames::conversation_over(&envelope)
                        .is_some_and(|over| calling::same_conversation(&over, &conversation))
                {
                    break Over::REMOTE;
                }
                if !calling::is_call_callback(&envelope, &call.identity.endpoint) {
                    continue;
                }
                let event = calling::call_event(&envelope);
                if matches!(event, CallEvent::Rejected { .. } | CallEvent::Accepted { early: true, .. })
                    && !call.expects_reply(&envelope)
                {
                    continue;
                }
                debug(&envelope, &event);
                match event {
                    CallEvent::Replaced(answer) => match take_call(teams, voice, &answer, call.identity.line(), None, (record, attempt)).await {
                        Ok(running) => {
                            record.step("goes on in the call replacing it", &[]);
                            next = Some(Running { other: call.other.take(), ..running });
                            break Over::LEFT;
                        }
                        Err(refused) => {
                            eprintln!("Teams call: the call taking this one's place: {}", refused.error.message);
                            if refused.step == Step::Media {
                                break Over::FAILED;
                            }
                        }
                    },
                    CallEvent::Transferred(transfer) => match follow_transfer(teams, voice, &transfer, &call.identity, call.link("leave"), (record, attempt)).await {
                        Ok(running) => {
                            record.step("goes on in the call it is transferred to", &[]);
                            next = Some(running);
                            break Over::TRANSFERRED;
                        }
                        Err(refused) => {
                            eprintln!("Teams call: the transfer: {}", refused.error.message);
                            if refused.step == Step::Media {
                                break Over::FAILED;
                            }
                        }
                    },
                    event => call.take(event).await,
                }
            }
        }
    };
    (over, next)
}

impl<'a> Live<'a> {
    fn new(teams: &'a Arc<TeamsSync>, voice: &'a VoiceController, record: &'a CallRecord, running: Running) -> Self {
        let Running { identity, created, test, layout, answered, leg, media_leg, invited, other, handover } = running;
        let keep_every = calling::keep_alive_every(None);
        Live {
            teams,
            voice,
            record,
            identity,
            created,
            test,
            layout,
            answered,
            answered_at: Arc::new(if answered { OnceLock::from(Instant::now()) } else { OnceLock::new() }),
            media_leg,
            leg,
            invited,
            refused: 0,
            handover,
            early: None,
            lobby: false,
            held_by_offer: false,
            hold: tokio::sync::watch::channel(hold::Context::default()).0,
            hold_bots: HashSet::new(),
            roster: BTreeMap::new(),
            taken: calling::Roster::default(),
            sources: BTreeMap::new(),
            retired: Retired::default(),
            shown: Vec::new(),
            other,
            members: Vec::new(),
            listed: false,
            gone: None,
            group: None,
            told: Told { request: 1, ..Told::default() },
            microphone: Microphone::default(),
            agreed: sdp::Sending::default(),
            own_share: OwnShare::default(),
            unannounced: None,
            offered: None,
            retry: Retry::default(),
            telling: Tellings::default(),
            acknowledged: Vec::new(),
            video_requests: tokio::task::JoinSet::new(),
            upkeep: tokio::task::JoinSet::new(),
            keep: None,
            check_number: 0,
            keep_every,
            keep_failures: 0,
        }
    }

    fn link(&self, name: &str) -> Option<String> {
        self.created.get("links")?.get(name)?.as_str().map(str::to_owned)
    }

    async fn post(&self, step: &'static str, link: &str, body: &Value) -> Result<Value, RestError> {
        let answer = self.teams.service.calling_post(link, &self.identity.chain, body).await;
        report(step, &answer, self.record);
        answer
    }

    async fn start(&mut self) {
        self.voice.last_participant(false);
        self.voice.remote_hold(None);
        self.offer_hold();
        if let Some(link) = self.link("updateEndpointMetadata") {
            let body = calling::endpoint_metadata(&self.identity.caller());
            let told = self.teams.service.calling_put(&link, &self.identity.chain, &body).await;
            report("endpoint metadata", &told, self.record);
        }
        if self.answered {
            self.register(false).await;
            self.settled().await;
            self.speak(false).await;
        }
    }

    async fn register(&mut self, replacing: bool) {
        self.telling.leg = Telling::default();
        self.check_number += 1;
        self.keep_failures = 0;
        self.keep = Some(Instant::now() + self.keep_every);
        if replacing {
            self.register_again();
        } else if let Some(link) = &self.leg.call_leg {
            let told = self.post("call leg", link, &calling::register_on_leg(&self.identity.caller())).await;
            self.telling.leg.answered(Some(&told));
        }
    }

    fn register_again(&mut self) {
        if let Some(link) = self.leg.call_leg.clone() {
            let request = Upkeep::Register(link.clone(), self.identity.route.clone());
            self.send_upkeep(request, link, calling::register_on_leg(&self.identity.caller()));
        }
    }

    async fn take_links(&mut self, newer: LegLinks) {
        let before = self.leg.call_leg.clone();
        self.leg.take(newer);
        self.offer_hold();
        if self.leg.call_leg != before {
            self.register(before.is_some()).await;
        }
    }

    /// The media negotiated anew: the media server greeted or asked again, what
    /// this side sends told, the others' videos shown.
    async fn settled(&mut self) {
        if self.group.is_none() && self.layout.is_group() {
            self.greet().await;
        } else {
            self.route().await;
        }
        self.tell().await;
        self.show_videos().await;
    }

    async fn greet(&mut self) {
        let Some(address) = sdp::data_stream(&self.layout) else { return };
        let mut channel = Channel::new(address);
        self.voice.send_data(channel.syn()).await;
        self.group = Some(Group {
            channel,
            routing: Routing::default(),
            received: Received::default(),
            watch: None,
            inbox: Inbox::default(),
            wished: Wished::default(),
        });
        self.route().await;
    }

    async fn route(&mut self) {
        let Some(mut group) = self.group.take() else { return };
        let requests = group.routing.plan(&sdp::video_slots(&self.layout), &self.sources);
        let after = group.watch.is_some();
        for (_, source, _) in requests.iter().filter(|(_, _, screen)| *screen) {
            group.watch = source.map(|_| Watch::new(group.received, after, Instant::now()));
        }
        self.request(&mut group, requests).await;
        self.group = Some(group);
    }

    /// Asks the media server for these videos on the data channel and, where
    /// Teams gives a link for it, there too: each way without waiting for the other.
    async fn request(&mut self, group: &mut Group, requests: Vec<(u32, Option<i64>, bool)>) {
        let slots = sdp::video_slots(&self.layout);
        let mut posts = Vec::new();
        for (stream, source, screen) in requests {
            if debugging() {
                eprintln!("teams call: asking for {source:?} on stream {stream}");
            }
            let request = group.channel.request(stream, source, screen);
            let mid = slots.iter().find(|slot| slot.stream_id == stream).map(|slot| slot.mid.as_str());
            posts.extend(match (&self.leg.channel_parameters, mid, &self.leg.video_control) {
                (Some(link), Some(mid), _) => Some((link.clone(), calling::request_video(mid, request.clone()))),
                (_, _, Some(link)) => Some((link.clone(), calling::control_video(request.clone()))),
                _ => None,
            });
            self.voice.send_data(group.channel.sr(request)).await;
        }
        if posts.is_empty() {
            return;
        }
        let (teams, chain, record) = (self.teams.clone(), self.identity.chain.clone(), self.record.clone());
        while self.video_requests.try_join_next().is_some() {}
        self.video_requests.spawn(async move {
            for (link, body) in posts {
                let answer = teams.service.calling_post(&link, &chain, &body).await;
                record.held("video request", &[outcome(&answer)]);
                said("video request", &answer);
            }
        });
    }

    fn asks_again(&self) -> Option<Instant> {
        self.group.as_ref()?.watch.as_ref()?.at()
    }

    fn watch(&mut self, received: Received) {
        let Some(group) = &mut self.group else { return };
        group.received = received;
        if let Some(watch) = &mut group.watch {
            watch.received(received, Instant::now());
        }
    }

    /// The others' shared screen gives no picture: it is asked for again.
    async fn ask_again(&mut self) {
        let Some(mut group) = self.group.take() else { return };
        if group.watch.as_mut().is_some_and(|watch| watch.due(Instant::now())) {
            self.record.held("their share", &[Fact::Word("asked for again")]);
            let asked = group.routing.screens(&sdp::video_slots(&self.layout));
            self.request(&mut group, asked).await;
        }
        self.group = Some(group);
    }

    /// What the media server says on the data channel.
    async fn hear(&mut self, frame: &[u8]) {
        let Some(group) = &mut self.group else { return };
        for message in group.inbox.take(frame) {
            let kind = message.get("type").and_then(Value::as_str).unwrap_or("");
            if kind == "vdclc" {
                self.wished(None, Wish::all(&message)).await;
            } else if kind == "sr_res" && message.get("result").and_then(Value::as_str) != Some("ok") {
                eprintln!("Teams call: a video request refused: {message}");
            } else if debugging() && !matches!(kind, "heartbeat" | "bwe") {
                eprintln!("teams call: data channel {kind}");
            }
        }
    }

    /// What the media server takes of this side's videos, its shared screen's followed.
    async fn wished(&mut self, sequence: Option<i64>, wishes: Vec<(i64, Wish)>) {
        let own = sdp::own_stream(&self.layout, sdp::Label::Screen).map(i64::from);
        let wish = wishes.iter().find(|(stream, _)| [own, self.own_share.stream].contains(&Some(*stream)));
        let (Some(group), Some((_, wish)), true) = (&mut self.group, wish, self.voice.snapshot().sharing) else {
            return;
        };
        let told = group.wished.hear(sequence, *wish, Instant::now());
        self.want(told).await;
    }

    async fn complete_picture(&mut self) {
        let told = self.group.as_mut().and_then(|group| group.wished.due(Instant::now()));
        self.want(told).await;
    }

    async fn want(&self, told: Option<Wish>) {
        let Some(wish) = told else { return };
        let taken = [("blocks", wish.blocks), ("rate", wish.rate), ("kbps", wish.bits)];
        let taken = taken.into_iter().filter_map(|(name, value)| Some(Fact::Count(name, value?.into())));
        let facts: Vec<Fact> = std::iter::once(Fact::Word("Teams takes")).chain(taken).collect();
        self.record.held("own share", &facts);
        self.voice.screen_wanted(wish.blocks, wish.rate, wish.bits, wish.fresh).await;
    }

    async fn description_failed(&mut self) {
        self.told.retry.stopped = true;
        if self.told.wanted.screen && !self.told.sent.screen {
            self.voice.end_share(ShareEnd::Refused).await;
        }
    }

    /// Tells Teams each change of what this side sends in a group call, as its web
    /// client does: the camera's capabilities before it first goes out, the sharer
    /// before a share, then every section's direction.
    async fn tell(&mut self) {
        let mut now = sent(self.voice);
        let snapshot = self.voice.snapshot();
        if snapshot.local_hold {
            now.camera = snapshot.camera;
            now.screen = false;
        }
        if now != self.told.wanted {
            self.told.wanted = now;
            self.told.retry = DescriptionRetry::default();
        }
        if !now.screen {
            self.own_share.accepted = None;
            self.unannounced = None;
            if let Some(group) = &mut self.group {
                group.wished.over();
            }
        }
        if !self.answered || !self.layout.is_group() || self.told.retry.stopped {
            return;
        }
        if self.told.retry.expired(Instant::now()) {
            return self.description_failed().await;
        }
        if self.told.retry.again.is_some_and(|at| at > Instant::now()) {
            return;
        }
        let Some(descriptions) = self.leg.media_descriptions.clone() else {
            if now.screen && !self.told.sent.screen {
                self.unannounced.get_or_insert_with(|| Instant::now() + ANNOUNCING);
            }
            return;
        };
        self.unannounced = None;
        for (step, label) in sdp::sending_steps(self.told.sent, now) {
            if label == sdp::Label::Camera && step.camera && !self.told.camera_described {
                self.told.camera_described = true;
                if let (Some(link), Some(mid)) =
                    (&self.leg.channel_parameters, sdp::own_mid(&self.layout, sdp::Label::Camera))
                {
                    let _ = self.post("camera's capabilities", link, &calling::camera_capabilities(mid, 1)).await;
                }
            }
            if label == sdp::Label::Screen
                && step.screen
                && let Some(link) = self.link("updateParticipantProperties")
            {
                self.told.shares += 1;
                let body = calling::screen_sharer(&self.identity.caller(), self.told.shares);
                let _ = self.post("screen sharer", &link, &body).await;
            }
            self.told.request += 1;
            let screen = label == sdp::Label::Screen;
            let sections = sdp::media_descriptions(&self.layout, step);
            let body = calling::update_media_descriptions(&self.identity.caller(), sections, screen, self.told.request);
            let started = Instant::now();
            if self.told.retry.expired(started) {
                return self.description_failed().await;
            }
            if let Err(e) = self.post("media descriptions", &descriptions, &body).await {
                self.told.retry.refused(e.status, started, Instant::now());
                if self.told.retry.stopped {
                    self.description_failed().await;
                }
                return;
            }
            if screen {
                let what = if step.screen { "accepted by Teams" } else { "end accepted by Teams" };
                self.record.step("own share", &[Fact::Word(what)]);
                if step.screen {
                    self.share_accepted();
                } else {
                    self.share_stopped();
                }
            }
            self.told.sent = step;
            self.told.retry = DescriptionRetry::default();
        }
    }

    fn share_stopped(&self) {
        self.hold.send_modify(|current| current.stops += 1);
    }

    fn share_accepted(&mut self) {
        if self.voice.snapshot().local_hold {
            return;
        }
        self.own_share.accepted = Some(Instant::now());
        self.voice.share_accepted();
    }

    /// No address came to announce the share at: it ends, unless one just did.
    async fn give_up_announcing(&mut self) {
        self.unannounced = None;
        if self.leg.media_descriptions.is_some() {
            return self.tell().await;
        }
        self.record.step("own share", &[Fact::Word("no address to announce it")]);
        self.voice.end_share(ShareEnd::Refused).await;
    }

    fn one_to_one(&self) -> bool {
        self.other.is_some() && self.roster.keys().filter(|id| !crate::teams::translate::bot(id)).nth(1).is_none()
    }

    fn offer_hold(&self) {
        let eligible = self.answered
            && !self.test
            && !self.lobby
            && self.one_to_one()
            && self.voice.snapshot().call_progress != Some(calling::Progress::Voicemail)
            && !self.other.as_ref().and_then(|other| other.mri.as_deref()).is_some_and(|id| {
                crate::teams::translate::bot(id) || id.to_ascii_lowercase().ends_with(calling::ECHO_BOT)
            });
        let link = self.leg.hold.as_ref().filter(|_| eligible);
        let transfer = self
            .leg
            .transfer
            .as_ref()
            .filter(|_| link.is_some() && self.voice.snapshot().state == ConnectionState::Connected);
        let peer = transfer.and_then(|_| {
            self.roster
                .keys()
                .find(|id| !crate::teams::translate::bot(id))
                .or_else(|| self.other.as_ref()?.mri.as_ref())
        });
        self.hold.send_if_modified(|current| {
            if current.link.as_ref() == link && current.transfer.as_ref() == transfer && current.peer.as_ref() == peer {
                return false;
            }
            current.link = link.cloned();
            current.transfer = transfer.cloned();
            current.peer = peer.cloned();
            true
        });
    }

    async fn remote_hold(&mut self, held: bool, by_offer: bool) {
        if held && (!self.answered || !self.one_to_one()) {
            return;
        }
        self.held_by_offer = held && by_offer;
        let label = held.then(|| {
            let id = other_side(&self.roster, self.other.as_ref());
            let name = if crate::teams::translate::bot(&id) {
                self.other.as_ref().and_then(|other| other.name.clone())
            } else {
                self.name_of(&id)
            };
            name.map_or_else(
                || crate::i18n::t("call.held").to_owned(),
                |name| crate::i18n::tf("call.heldBy", &[("name", &name)]),
            )
        });
        if self.voice.remote_hold(label) {
            self.voice.end_share(ShareEnd::Held).await;
        }
    }

    /// Ends this side's share when the `offer` holds the call or, in a call with
    /// one person, brings their screen; a group call's roster tells the latter.
    async fn give_way(&mut self, offer: &str, next: &sdp::Layout) {
        if sdp::on_hold(offer) {
            self.remote_hold(true, true).await;
            return;
        }
        if self.held_by_offer && !next.is_group() {
            self.remote_hold(false, false).await;
        }
        if !self.voice.snapshot().sharing {
            return;
        }
        let shown = |layout: &sdp::Layout| screen_streams(layout).iter().any(|stream| !self.retired.hides(stream));
        if !next.is_group() && shown(next) && !shown(&self.layout) {
            self.voice.end_share(ShareEnd::Taken(self.name_of(&other_side(&self.roster, self.other.as_ref())))).await;
        }
    }

    /// The other side's videos to the sidecar, when they changed: in a group call
    /// the ones its media server was asked for, whose each is; otherwise they are all
    /// [`other_side`]'s, who joins the list if Teams' does not name them.
    async fn show_videos(&mut self) {
        let videos: Vec<RemoteVideo> = match &self.group {
            Some(group) => group
                .routing
                .shown(&sdp::video_slots(&self.layout))
                .into_iter()
                .map(|(stream, member, screen)| RemoteVideo { stream, member, screen })
                .collect(),
            None => {
                let member = other_side(&self.roster, self.other.as_ref());
                sdp::remote_videos(&self.layout)
                    .into_iter()
                    .filter_map(|(stream, label)| {
                        let screen = label == sdp::Label::Screen;
                        if screen && self.retired.hides(&stream) {
                            return None;
                        }
                        Some(RemoteVideo { stream, member: member.clone(), screen })
                    })
                    .collect()
            }
        };
        if videos != self.shown {
            let shares = |videos: &[RemoteVideo]| videos.iter().any(|video| video.screen);
            match (shares(&self.shown), shares(&videos)) {
                (false, true) => self.record.step("their share", &[Fact::Word("announced")]),
                (true, false) => self.record.step("their share", &[Fact::Word("over")]),
                _ => {}
            }
            self.shown = videos.clone();
            self.show_members().await;
            self.voice.remote_videos(videos).await;
        }
    }

    /// Everyone listed, and whoever's video is shown without being so.
    async fn show_members(&mut self) {
        let meeting = !self.one_to_one();
        let listed =
            self.roster.iter().filter(|(id, _)| meeting || !self.hold_bots.contains(*id)).map(|(id, person)| {
                RemoteMember {
                    id: id.clone(),
                    name: if person.held && meeting {
                        crate::i18n::tf("call.memberHeld", &[("name", &person.name)])
                    } else {
                        person.name.clone()
                    },
                    muted: person.muted,
                }
            });
        let unlisted = self.shown.iter().map(|video| &video.member).find(|id| !self.roster.contains_key(*id));
        let unlisted = unlisted
            .filter(|id| self.group.is_none() && !self.hold_bots.contains(*id))
            .map(|id| RemoteMember { id: id.clone(), name: self.name_of(id).unwrap_or_default(), muted: false });
        let members: Vec<RemoteMember> = listed.chain(unlisted).collect();
        if members != self.members {
            self.members = members.clone();
            self.voice.remote_roster(members).await;
        }
    }

    fn name_of(&self, id: &str) -> Option<String> {
        let listed = self.roster.get(id).map(|person| person.name.clone()).filter(|name| !name.is_empty());
        listed.or_else(|| self.other.as_ref()?.name.clone()).filter(|name| !name.is_empty())
    }

    /// Tells the others whether this side's microphone is muted.
    async fn speak(&mut self, repeat: bool) {
        if !self.answered {
            return;
        }
        let muted = !self.voice.snapshot().microphone;
        if !muted
            && std::mem::take(&mut self.microphone.silenced)
            && let Some(link) = calling::conversation_link(&self.created, "unmute")
        {
            let _ = self.post("unmute", &link, &calling::ask_unmute(&self.identity.caller())).await;
        }
        let Some(sequence) = self.microphone.tell(muted, repeat) else { return };
        if let Some(link) = calling::conversation_link(&self.created, "updateEndpointState") {
            let body = calling::microphone_state(&self.identity.caller(), muted, sequence, self.layout.is_group());
            let _ = self.post("microphone", &link, &body).await;
        }
    }

    fn follow_route(&mut self) -> bool {
        let Some(route) = self.teams.call_route().filter(|route| *route != self.identity.route) else { return false };
        if debugging() {
            eprintln!("teams call: the socket's route moved: the call's callbacks follow it");
        }
        self.record.step("address", &[Fact::Word("changed")]);
        self.identity.route = route;
        self.telling = Tellings { leg: Telling::due(), conversation: Telling::due() };
        true
    }

    fn send_upkeep(&mut self, request: Upkeep, link: String, body: Value) {
        let teams = self.teams.clone();
        let chain = self.identity.chain.clone();
        self.upkeep.spawn(async move {
            let answer = teams.service.calling_post(&link, &chain, &body).await;
            (request, answer)
        });
    }

    fn tell_route(&mut self) {
        if self.teams.call_route().as_ref() != Some(&self.identity.route) {
            self.telling.hold();
            return;
        }
        if self.telling.leg.is_due() {
            self.telling.leg.at = None;
            self.register_again();
        }
        if self.telling.conversation.is_due() {
            self.telling.conversation.at = None;
            if let Some(link) = self.link("notificationLinks") {
                let request = Upkeep::Notify(self.identity.route.clone());
                self.send_upkeep(request, link, calling::notification_links(&self.identity.caller()));
            }
        }
    }

    fn keep_alive(&mut self) {
        self.keep = None;
        let Some(link) = self.leg.call_leg.clone() else { return };
        self.check_number += 1;
        self.send_upkeep(Upkeep::Keep(self.check_number), link, calling::keep_alive());
    }

    fn registered(&mut self, answer: &Result<Value, RestError>) {
        if matches!(answer, Err(e) if matches!(e.status, 404 | 410)) {
            self.gone = Some(Over::REMOTE);
        }
        self.telling.leg.answered(Some(answer));
    }

    fn renewed(&mut self, request: Upkeep, answer: Result<Value, RestError>) {
        match request {
            Upkeep::Register(leg, route) => {
                report("call leg", &answer, self.record);
                if self.leg.call_leg.as_ref() == Some(&leg) && self.identity.route == route {
                    self.registered(&answer);
                }
            }
            Upkeep::Notify(route) => {
                report("notification links, on the new route", &answer, self.record);
                if self.identity.route == route {
                    self.telling.conversation.answered(Some(&answer));
                }
            }
            Upkeep::Keep(number) => {
                if number != self.check_number {
                    return;
                }
                self.record.held("keep-alive", &[outcome(&answer)]);
                let mut every = self.keep_every;
                match answer {
                    Ok(_) => self.keep_failures = 0,
                    Err(e) if matches!(e.status, 404 | 410) => {
                        self.gone = Some(Over::REMOTE);
                        return;
                    }
                    Err(_) => {
                        self.keep_failures += 1;
                        if let Some(again) = calling::keep_alive_retry(self.keep_failures) {
                            every = again.min(every);
                        } else {
                            self.keep_failures = 0;
                        }
                    }
                }
                self.keep = Some(Instant::now() + every);
                self.renew_notifications();
            }
            Upkeep::Renew => {
                self.record.held("notification links", &[outcome(&answer)]);
                said("notification links", &answer);
            }
        }
    }

    fn renew_notifications(&mut self) {
        if let Some(link) = self.link("notificationLinks") {
            self.send_upkeep(Upkeep::Renew, link, calling::notification_links(&self.identity.caller()));
        }
    }

    /// This side's own new offer to Teams: its camera or screen started or
    /// stopped, or its connection is restarted.
    async fn offer(&mut self, made: LocalOffer) {
        self.retry.at = None;
        let Some(link) = self.leg.renegotiation.clone().or_else(|| calling::renegotiation_link(&self.created)) else {
            eprintln!("Teams call: no link to offer anew on");
            self.record.step("new offer", &[Fact::Word("no link")]);
            self.voice.offer_rejected().await;
            if sending(self.voice).screen && !self.agreed.screen {
                self.voice.end_share(ShareEnd::Refused).await;
            }
            return;
        };
        let renewal = if made.fresh {
            Renewal::Fresh
        } else if made.restart {
            Renewal::Restart
        } else {
            Renewal::Change
        };
        let sending = sending(self.voice);
        if renewal == Renewal::Fresh {
            self.renew(if self.layout.is_group() { sdp::Layout::group() } else { sdp::Layout::default() });
        }
        let offer = sdp::teams_offer(&made.sdp, sending, &mut self.layout);
        if debugging() {
            eprintln!("teams call: offering ({renewal:?}) {}", sdp::sdp_sections(&offer));
        }
        let what = match renewal {
            Renewal::Fresh => "on a new connection",
            Renewal::Restart => "restarts the connection",
            Renewal::Change => "changes the videos",
        };
        self.record.step("offers again", &[Fact::Word(what)]);
        record_candidates(self.record, &made.sdp, &offer);
        let modalities = sdp::modalities(&self.layout, sending);
        let before = std::mem::replace(&mut self.agreed, sending);
        let callback = calling::random_id();
        let caller = calling::Caller { random: &callback, ..self.identity.caller() };
        let screen = before.screen != sending.screen;
        let mut body = calling::renegotiate(&caller, &offer, self.media_leg.as_deref(), &modalities, screen, renewal);
        if renewal == Renewal::Fresh && self.layout.is_group() {
            calling::describe_media(&mut body, sdp::media_descriptions(&self.layout, sdp::Sending::default()));
        }
        self.offered = Some(Offered { callback, at: Instant::now(), renewal, before });
        if let Err(e) = self.post("new offer", &link, &body).await {
            self.withdraw(e.status == 491).await;
        }
    }

    /// Takes this side's last offer back; with `again` it goes out anew, the
    /// other negotiation given the time to end.
    async fn withdraw(&mut self, again: bool) {
        self.layout.withdraw();
        let Some(offered) = self.offered.take() else { return };
        let wanted = std::mem::replace(&mut self.agreed, offered.before);
        if again && self.retry.refused(offered.at, Instant::now()) {
            self.retry.restarts = offered.renewal != Renewal::Change;
            return;
        }
        self.retry = Retry::default();
        self.voice.offer_rejected().await;
        if wanted.screen && !offered.before.screen {
            self.voice.end_share(ShareEnd::Refused).await;
        }
    }

    async fn offers_due(&mut self) {
        if self.offered.as_ref().is_some_and(|offered| offered.at.elapsed() > ANSWER) {
            eprintln!("Teams call: an offer went unanswered");
            self.record.step("new offer", &[Fact::Word("never answered")]);
            self.withdraw(true).await;
        }
        if self.retry.at.is_some_and(|at| at <= Instant::now()) {
            if !self.retry.restarts && sending(self.voice) == self.agreed {
                self.retry = Retry::default();
                self.voice.offer_rejected().await;
                return;
            }
            self.retry.at = None;
            self.voice.offer_again().await;
        }
    }

    fn expects_reply(&self, envelope: &Value) -> bool {
        let endpoint = &self.identity.endpoint;
        let on_leg = calling::is_call_callback(envelope, &format!("{endpoint}/{}", self.identity.random));
        if !self.answered {
            return on_leg;
        }
        self.offered.as_ref().is_some_and(|offer| {
            on_leg || calling::is_call_callback(envelope, &format!("{endpoint}/{}", offer.callback))
        })
    }

    async fn take(&mut self, event: CallEvent) {
        match event {
            CallEvent::Negotiation { .. } => self.answer(event).await,
            CallEvent::Accepted { .. } => self.accepted(event).await,
            CallEvent::Relinked(links) => self.take_links(links).await,
            CallEvent::Wishes { sequence, wishes } => self.wished(sequence, wishes).await,
            CallEvent::Retargeted { ok, playback } => {
                if playback {
                    self.remote_hold(true, false).await;
                }
                if debugging() || !ok {
                    eprintln!("teams call: moved to the new connection: {}", if ok { "done" } else { "refused" });
                }
            }
            CallEvent::Rejected { reason, crossed } => {
                eprintln!("Teams call: an offer refused: {reason}");
                let how = if crossed { "refused, another negotiation running" } else { "refused" };
                self.record.step("new offer", &[Fact::Word(how)]);
                self.withdraw(crossed).await;
            }
            CallEvent::Roster(update) => self.take_roster(update).await,
            CallEvent::NotComing => {
                self.refused += 1;
                self.record.step("someone called is not coming", &[]);
                if !self.answered && self.invited > 0 && self.refused >= self.invited {
                    self.gone = Some(Over::UNANSWERED);
                }
            }
            CallEvent::Progress(progress) => {
                if !self.answered && !self.layout.is_group() {
                    crate::voice::note(&format!("Teams call progress: {progress:?}"));
                    let what = match progress {
                        calling::Progress::Ringing => "ringing",
                        calling::Progress::Forwarded => "forwarded",
                        calling::Progress::Voicemail => "voicemail",
                    };
                    self.record.step("progress", &[Fact::Word(what)]);
                    self.voice.call_progress(Some(progress));
                }
            }
            CallEvent::Ended(end) => self.gone = Some(Over::ended(end, self.answered_at.get().copied())),
            CallEvent::Replaced(_) | CallEvent::Transferred(_) | CallEvent::Other => {}
        }
    }

    async fn answer(&mut self, event: CallEvent) {
        let CallEvent::Negotiation { sdp, sdp_type, answer_link, rejection, media_leg, links, fresh, escalation } =
            event
        else {
            return;
        };
        if debugging() {
            let how = if fresh { " on a new connection" } else { "" };
            eprintln!("teams call: new offer{how} {}", sdp::sdp_sections(&sdp));
        }
        let how = if fresh { "on a new connection" } else { "on this connection" };
        self.record.step("Teams offers", &[Fact::Word(how)]);
        self.identity.speak(sdp_type);
        self.layout.withdraw();
        self.retry.way_free();
        if let Some(offered) = self.offered.take() {
            self.agreed = offered.before;
        }
        if media_leg.is_some() {
            self.media_leg = media_leg;
        }
        self.take_links(links).await;
        let Some(answer) = self.answered_sdp(&sdp, fresh).await else {
            eprintln!("Teams call: a new offer this side cannot answer");
            self.record.step("Teams' offer", &[Fact::Word("cannot be answered")]);
            if let Some(link) = rejection {
                let _ = self.post("refusal", &link, &calling::negotiation_failure(&self.identity.caller())).await;
            }
            return;
        };
        let sending = sending(self.voice);
        let answer = sdp::teams_answer(&answer, &sdp, sending, &self.layout);
        if debugging() {
            eprintln!("teams call: answering {}", sdp::sdp_sections(&answer));
        }
        let modalities = sdp::modalities(&self.layout, sending);
        let leg = self.media_leg.as_deref();
        let body = calling::answer_negotiation(&self.identity.caller(), &answer, leg, &modalities, fresh, escalation);
        let _ = self.post("new offer's answer", &answer_link, &body).await;
        self.settled().await;
    }

    /// The sidecar's answer to Teams' new offer, a `fresh` one on a new connection.
    async fn answered_sdp(&mut self, sdp: &str, fresh: bool) -> Option<String> {
        if !fresh {
            let mut layout = self.layout.clone();
            let plain = sdp::plain_offer(sdp, &mut layout)?;
            self.give_way(sdp, &layout).await;
            let answer = self.voice.answer_remote_offer(&plain).await?;
            self.layout = layout;
            return Some(answer);
        }
        let mut layout = if sdp::from_media_server(sdp) { sdp::Layout::group() } else { sdp::Layout::default() };
        let plain = sdp::plain_offer(sdp, &mut layout)?;
        self.give_way(sdp, &layout).await;
        let answer = self.voice.answer_fresh_offer(&plain, layout.is_group().then_some(datachannel::LABEL)).await?;
        self.renew(layout);
        Some(answer)
    }

    /// A new connection: a group call's media server is told anew what this side sends.
    fn renew(&mut self, layout: sdp::Layout) {
        if layout.is_group() {
            self.voice.share_unsettled();
        } else {
            self.voice.last_participant(false);
        }
        self.layout = layout;
        self.group = None;
        self.told.sent = sdp::Sending::default();
        self.told.retry = DescriptionRetry::default();
    }

    async fn accepted(&mut self, event: CallEvent) {
        let CallEvent::Accepted { sdp, sdp_type, early, acknowledge, links, keep_alive_seconds, lobby } = event else {
            return;
        };
        self.identity.speak(sdp_type);
        if self.lobby != lobby {
            let what = if lobby { "waiting in the meeting's lobby" } else { "let in from the meeting's lobby" };
            eprintln!("Teams call: {what}");
            self.record.step("lobby", &[Fact::Word(if lobby { "waiting" } else { "let in" })]);
        }
        self.lobby = lobby;
        if let Some(seconds) = keep_alive_seconds {
            self.keep_every = calling::keep_alive_every(Some(seconds));
            self.keep = Some(Instant::now() + self.keep_every);
        }
        if early && self.answered && self.layout.offering() {
            self.take_links(links).await;
            let Some(answer) = sdp.and_then(|sdp| sdp::plain_answer(&sdp, &mut self.layout)) else {
                eprintln!("Teams call: an answer without audio");
                return;
            };
            self.record.step("new offer", &[Fact::Word("answered")]);
            self.voice.remote_answer(&answer).await;
            if self.agreed.screen && self.offered.as_ref().is_some_and(|offered| !offered.before.screen) {
                self.record.step("own share", &[Fact::Word("accepted by Teams")]);
                self.share_accepted();
            } else if !self.agreed.screen && self.offered.as_ref().is_some_and(|offered| offered.before.screen) {
                self.share_stopped();
            }
            self.offered = None;
            self.retry = Retry::default();
            if let Some(link) = acknowledge {
                let _ = self.post("answer's acknowledgement", &link, &json!({})).await;
            }
            self.settled().await;
            return;
        }
        // A media server's answer is the call's; a person's client answers before they pick up.
        if early && !self.answered && !self.layout.is_group() {
            self.record.step("answer before the pick-up", &[]);
            self.early = sdp;
            self.take_links(links).await;
            if let Some(link) = acknowledge {
                let _ = self.post("early answer's acknowledgement", &link, &json!({})).await;
            }
            return;
        }
        let picked_up = !self.answered;
        if picked_up {
            self.record.step("picked up", &[]);
            let early = self.early.take();
            let Some(answer) = sdp.or(early).and_then(|sdp| sdp::plain_answer(&sdp, &mut self.layout)) else {
                eprintln!("Teams call: picked up without audio");
                self.gone = Some(Over::FAILED);
                return;
            };
            if self.voice.snapshot().call_progress != Some(calling::Progress::Voicemail) {
                self.voice.call_progress(None);
            }
            self.answered = true;
            self.answered_at.get_or_init(Instant::now);
            self.voice.remote_answer(&answer).await;
        }
        if let Some(link) = acknowledge.filter(|link| !self.acknowledged.contains(link)) {
            let body = calling::acknowledge_acceptance(&self.identity.caller());
            if let Ok(answer) = self.post("acknowledgement", &link, &body).await {
                self.leg.take(LegLinks { call_leg: None, ..LegLinks::of(&answer) });
                self.acknowledged.push(link);
            }
        }
        self.take_links(links).await;
        if debugging() && self.leg.renegotiation.is_none() {
            eprintln!("teams call: no renegotiation link");
        }
        self.settled().await;
        // A lobby's admission counts as another join, whose first state Teams ignores.
        self.microphone.told = None;
        self.speak(false).await;
        if picked_up {
            self.hand_over(0).await;
        }
        if picked_up
            && self.test
            && let Some(link) = self.link("addParticipant")
        {
            let body = calling::invite_test_bot(&self.identity.caller(), &calling::random_id());
            let _ = self.post("test bot", &link, &body).await;
        }
    }

    /// Tells who transferred the call how the new one went, and leaves theirs.
    async fn hand_over(&mut self, code: u16) {
        let Some(Handover { completion, leave, from }) = self.handover.take() else { return };
        if let Some(link) = completion {
            let told = self.teams.service.calling_post(&link, &from.chain, &calling::transfer_completed(code)).await;
            report("transfer's outcome", &told, self.record);
        }
        if let Some(link) = leave {
            let left = self.teams.service.calling_post(&link, &from.chain, &calling::leave_call(&from.caller())).await;
            report("leaving the transferred call", &left, self.record);
        }
    }

    async fn take_roster(&mut self, update: calling::RosterUpdate) {
        let Some((changed, members)) = self.taken.take(update) else {
            if debugging() {
                eprintln!("teams call: a stale roster dropped");
            }
            return;
        };
        let company = |roster: &BTreeMap<String, Person>| roster.keys().any(|id| !crate::teams::translate::bot(id));
        let before = company(&self.roster);
        let mut audio = None;
        if let Some(named) = members {
            let kept = |mri: &String, named: &HashSet<String>| named.contains(&mri.to_ascii_lowercase());
            self.roster.retain(|mri, _| kept(mri, &named));
            self.hold_bots.retain(|mri| kept(mri, &named));
            self.sources.retain(|mri, _| kept(mri, &named));
        }
        let precedes = self.own_share.precedes();
        let mut taker = None;
        for change in changed {
            if change.details_only {
                continue;
            }
            if change.mri.eq_ignore_ascii_case(&self.identity.mri) {
                self.told_of_self(&change).await;
            } else if change.present {
                let before = self.sources.get(&change.mri).map(Vec::as_slice).unwrap_or_default();
                self.retired.roster(before, &change.sources, screen_streams(&self.layout));
                if !shares(before) && shares(&change.sources) {
                    taker = Some((change.mri.clone(), change.name.clone()));
                }
                self.sources.insert(change.mri.clone(), change.sources);
                if crate::teams::translate::bot(&change.mri)
                    && self.voice.hiding_peer_hold()
                    && self.one_to_one()
                    && !self.roster.contains_key(&change.mri)
                {
                    self.hold_bots.insert(change.mri.clone());
                }
                let person = self.roster.entry(change.mri.clone()).or_insert_with(|| Person {
                    name: String::new(),
                    muted: false,
                    held: false,
                });
                if !change.name.is_empty() {
                    person.name = change.name;
                }
                person.muted = change.muted;
                if !crate::teams::translate::bot(&change.mri)
                    && let Some(held) = change.audio_held
                {
                    person.held = held;
                    audio = Some(held);
                }
            } else {
                self.sources.remove(&change.mri);
                self.roster.remove(&change.mri);
                self.hold_bots.remove(&change.mri);
            }
        }
        self.offer_hold();
        let after = company(&self.roster);
        if !self.one_to_one() || (before && !after) {
            if self.other.is_some() {
                self.remote_hold(false, false).await;
            }
        } else if let Some(held) = audio {
            self.remote_hold(held, false).await;
        }
        if before != after && self.answered && self.other.is_some() && self.layout.is_group() {
            self.voice.last_participant(!after);
        }
        if let Some((mri, name)) = taker {
            // Both told of at once: each side alone comes to the same one.
            let first = self.own_share.listed && mri.to_ascii_lowercase() < self.identity.mri.to_ascii_lowercase();
            if precedes || first {
                self.voice.end_share(ShareEnd::Taken(Some(name).filter(|name| !name.is_empty()))).await;
            }
        }
        self.route().await;
        self.show_members().await;
        self.show_videos().await;
        self.show_members().await;
    }

    /// The roster's word on this account. It may name only what changed, so an
    /// endpoint it no longer names is gone only once its leg says so too.
    async fn told_of_self(&mut self, change: &calling::RosterChange) {
        if change.endpoints.iter().any(|id| id.eq_ignore_ascii_case(&self.identity.endpoint)) {
            self.listed = true;
            let listed = shares(&change.sources);
            if listed && !self.own_share.listed {
                self.record.step("own share", &[Fact::Word("shown by the roster")]);
            }
            self.own_share.listed = listed;
            if let Some(source) = change.sources.iter().find(|source| source.screen) {
                self.own_share.stream = Some(source.id);
            }
            if self.microphone.silences(change.server_muted) && self.voice.snapshot().microphone {
                self.voice.set_microphone(false).await;
            }
            return;
        }
        if !std::mem::take(&mut self.listed) {
            return;
        }
        let Some(link) = self.leg.call_leg.clone() else { return };
        let leg = self.teams.service.calling_post(&link, &self.identity.chain, &calling::keep_alive()).await;
        if leg.is_err_and(|e| matches!(e.status, 404 | 406 | 410)) {
            self.gone = Some(if change.present { Over::ELSEWHERE } else { Over::REMOTE });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_share_the_roster_saw_stop_retires_its_direct_section() {
        let camera = Source { id: 1, screen: false, live: true };
        let idle = Source { id: 2, screen: true, live: false };
        let shared = Source { id: 2, screen: true, live: true };
        let screens = || vec!["teams-6".to_owned()];
        let mut retired = Retired::default();
        retired.roster(&[], &[camera.clone(), idle.clone()], screens());
        retired.roster(&[camera.clone(), idle.clone()], &[camera.clone(), idle.clone()], screens());
        assert!(!retired.hides("teams-6"), "a roster that never told the share live keeps it shown");
        retired.roster(&[camera.clone(), idle.clone()], &[camera.clone(), shared.clone()], screens());
        retired.roster(&[camera.clone(), shared.clone()], &[camera.clone(), idle.clone()], screens());
        assert!(retired.hides("teams-6"), "a share the roster saw stop is hidden");
        assert!(!retired.hides("teams-7"), "a share restarted on a new section is shown");
        retired.roster(&[camera.clone(), idle], &[camera, shared], screens());
        assert!(!retired.hides("teams-6"), "a share live again is shown");
    }

    #[test]
    fn description_retries_keep_the_first_deadline_and_stop_on_permanent_refusal() {
        let start = Instant::now();
        let mut retry = DescriptionRetry::default();
        for sec in (0..30).step_by(2) {
            let at = start + Duration::from_secs(sec);
            retry.refused(406, at, at);
            assert!(!retry.stopped);
            assert_eq!(retry.again, Some(at + ROUTE_CHECK));
        }
        assert!(retry.expired(start + Duration::from_secs(30)));
        let mut conflict = DescriptionRetry::default();
        for count in 1..=5 {
            conflict.refused(491, start, start);
            assert_eq!(conflict.stopped, count == 5);
        }
        retry.refused(403, start, start);
        assert!(retry.stopped);
    }

    #[test]
    fn an_offer_refused_for_another_negotiation_goes_again_for_90_s() {
        let pressed = Instant::now();
        let (mut retry, mut now, mut waits) = (Retry::default(), pressed, Vec::new());
        while retry.refused(pressed, now) {
            let at = retry.at.unwrap();
            waits.push((at - now).as_secs());
            now = at;
        }
        assert!(waits[0] < 2);
        assert_eq!(waits[1..6], [2, 4, 8, 10, 10]);
        assert_eq!(now, pressed + PATIENCE);
        assert!(retry.at.is_none() && retry.since.is_none(), "a later press waits as long");
        assert!(retry.refused(now, now) && retry.refused(now, now));
        retry.way_free();
        assert!(retry.at.is_none() && retry.since == Some(now));
        assert!(retry.refused(now, now));
        assert!(retry.at.unwrap() - now < Duration::from_secs(2), "soon again once the way is free");
    }

    #[test]
    fn the_other_sides_videos_are_theirs_whatever_the_list_says() {
        let bob = Other { mri: Some("8:orgid:bob".into()), name: Some("Bob".into()) };
        let whose = |listed: &[&str], other: Option<&Other>| {
            let person = |mri: &&str| (mri.to_string(), Person { name: String::new(), muted: false, held: false });
            other_side(&listed.iter().map(person).collect(), other)
        };
        assert_eq!(whose(&[], Some(&bob)), "8:orgid:bob");
        assert_eq!(whose(&["8:orgid:bob"], Some(&bob)), "8:orgid:bob");
        assert_eq!(whose(&["28:recorder"], Some(&bob)), "8:orgid:bob");
        assert_eq!(whose(&["28:recorder", "8:orgid:bob"], None), "8:orgid:bob");
        assert_eq!(whose(&["8:orgid:ada", "8:orgid:Bob"], Some(&bob)), "8:orgid:Bob");
        assert_eq!(whose(&["8:orgid:ada"], Some(&bob)), "8:orgid:ada", "someone else took the call");
        assert_eq!(whose(&["28:echo"], None), "28:echo", "a test call");
        assert_eq!(whose(&[], None), SOMEONE);
    }

    #[test]
    fn a_microphone_is_told_on_each_change_and_a_few_times_again() {
        let mut microphone = Microphone::default();
        assert_eq!(microphone.tell(false, false), Some(2), "at the join");
        assert_eq!(microphone.tell(false, false), None);
        assert_eq!([(); 3].map(|()| microphone.tell(false, true)), [Some(3), Some(4), None]);
        assert_eq!(microphone.tell(true, true), Some(5));
    }

    #[test]
    fn someone_muting_this_side_silences_it_once() {
        let mut microphone = Microphone::default();
        assert!(!microphone.silences(false));
        assert!(microphone.silences(true));
        assert!(!microphone.silences(true), "a roster repeating it leaves an unmute asked meanwhile alone");
        assert!(microphone.silenced);
        assert!(!microphone.silences(false));
        assert!(microphone.silences(true));
    }
}
