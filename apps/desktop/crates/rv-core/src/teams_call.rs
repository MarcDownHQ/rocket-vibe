//! A Teams call the app carries itself (brain/architecture/native-calls.md): this
//! side speaks Teams' signalling over the account's tokens and socket, the voice
//! sidecar offers and carries the media, the cameras and shared screens included.

use std::sync::Arc;
use std::time::Duration;

use rv_voice_protocol::IceServerSpec;
use serde_json::Value;

use crate::call_record::{By, CallRecord, Direction, Fact, candidates, outcome};
use crate::session::Session;
use crate::sync::Backend;
use crate::teams::calling::{self, Caller};
use crate::teams::datachannel;
use crate::teams::frames::{Answering, Offer, offered};
use crate::teams::sdp;
use crate::teams::sync::TeamsSync;
use crate::voice::{Attempt, VoiceController, VoiceError};
use rv_provider::rest::RestError;

mod awake;
mod picker;
pub use picker::TransferTarget;
mod running;

use running::carry;

/// How long a placed call rings before this side gives up, should Teams never say.
const RINGING: Duration = Duration::from_secs(90);
/// How long the relays' credentials may take before a call goes without them.
const RELAYS: Duration = Duration::from_secs(5);
/// How long after the answer a conversation's end push is believed.
const SETTLED: Duration = Duration::from_secs(5);
/// The receive-only video sections a group call offers besides this side's
/// camera and screen sections, which receive too: four cameras and a shared
/// screen in all.
const GROUP_RECEIVERS: usize = 3;
/// What a phone number's MRI starts with.
const PHONE: &str = "4:";
const ROUTE_WAIT: Duration = Duration::from_secs(20);

/// Who a call goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// This chat's people.
    Room(String),
    /// These accounts directly, by MRI, with no chat of this client's to go through
    /// (someone of another tenant, whom its people search does not find).
    People(Vec<String>),
    /// Microsoft's Test Call bot, which plays back what it hears and rings no one.
    TestCall,
    /// The call ringing in this chat, answered here.
    Incoming(String),
    /// The call running in this chat, joined: a call card's Join. A group chat
    /// with none running is an error; a one-to-one chat rings as [`Target::Room`].
    Join(String),
}

#[derive(Clone)]
pub struct WindowCall {
    session: Arc<Session>,
    destination: Destination,
}

#[derive(Clone)]
enum Destination {
    Known(Target),
    Card { room: String, id: String },
    Profile { username: String, room: Arc<std::sync::OnceLock<String>> },
}

impl WindowCall {
    pub fn new(session: Arc<Session>, target: Target) -> Self {
        Self { session, destination: Destination::Known(target) }
    }

    pub fn card(session: Arc<Session>, room: String, id: String) -> Self {
        Self { session, destination: Destination::Card { room, id } }
    }

    pub fn profile(session: Arc<Session>, username: String) -> Self {
        Self { session, destination: Destination::Profile { username, room: Arc::default() } }
    }

    pub fn incoming(session: Arc<Session>, id: &str) -> Self {
        let target = if session.teams_call_answerable(id) {
            Target::Incoming(id.to_owned())
        } else {
            Target::Join(id.to_owned())
        };
        Self::new(session, target)
    }

    pub fn chat(&self) -> Option<(Arc<Session>, String)> {
        let room = match &self.destination {
            Destination::Known(Target::Room(room) | Target::Join(room) | Target::Incoming(room))
            | Destination::Card { room, .. } => room,
            Destination::Profile { room, .. } => room.get()?,
            _ => return None,
        };
        (!room.starts_with(crate::call_ring::TEAMS_RING_PREFIX)).then(|| (self.session.clone(), room.clone()))
    }

    pub fn outgoing(&self) -> bool {
        match &self.destination {
            Destination::Known(Target::Room(room)) => !self.session.teams_thread_call(room),
            Destination::Known(Target::People(_)) | Destination::Profile { .. } => true,
            _ => false,
        }
    }

    pub fn retry(&self) -> Option<Self> {
        match &self.destination {
            Destination::Known(target) => Some(Self::new(self.session.clone(), target.retry()?)),
            _ => Some(self.clone()),
        }
    }

    pub fn retry_label(&self) -> &'static str {
        if self.outgoing() { "call.again" } else { "call.join_again" }
    }

    pub async fn link(&self) -> Option<String> {
        let (session, room) = self.chat()?;
        match &self.destination {
            Destination::Card { id, .. } => session.join_call(id).await,
            Destination::Known(Target::Room(_)) | Destination::Profile { .. } => session.start_call(&room).await,
            _ => session.join_call(&room).await,
        }
        .ok()
    }

    pub async fn place(self, voice: &VoiceController, attempt: Attempt, title: &str) {
        if voice.left(attempt) {
            return;
        }
        if !crate::voice::available() {
            voice.over_early("voice_unavailable").await;
            return;
        }
        let target = match self.destination {
            Destination::Known(target) => target,
            Destination::Card { room, .. } => Target::Join(room),
            Destination::Profile { username, room } => {
                if let Some(id) = room.get() {
                    Target::Room(id.clone())
                } else {
                    match voice.unless_left(attempt, self.session.open_dm(&username)).await {
                        Some(Ok(id)) => {
                            let _ = room.set(id.clone());
                            Target::Room(id)
                        }
                        Some(Err(error)) => return failed(voice, attempt, &error).await,
                        None => return,
                    }
                }
            }
        };
        if !voice.left(attempt)
            && let Err(error) = self.session.place_teams_call(voice, target, title).await
        {
            failed(voice, attempt, &error).await;
        }
    }
}

impl Target {
    pub fn retry(&self) -> Option<Self> {
        match self {
            Self::Incoming(room) | Self::Room(room) | Self::Join(room)
                if room.starts_with(crate::call_ring::TEAMS_RING_PREFIX) =>
            {
                None
            }
            Self::Incoming(room) => Some(Self::Join(room.clone())),
            _ => Some(self.clone()),
        }
    }
}

async fn failed(voice: &VoiceController, attempt: Attempt, error: &RestError) {
    if voice.left(attempt) || voice.snapshot().ended.is_some() {
        return;
    }
    let reason = match error.status {
        403 => "not_allowed",
        404 | 410 => "not_found",
        408 | 504 => "timed_out",
        0 if error.message == "Teams call timed out" => "timed_out",
        0 => "connection_lost",
        200 => match error.message.as_str() {
            "call: socket not registered" => "connection_lost",
            "call: no offer" | "call: no answer" | "call: an offer without audio" => "connection_failed",
            "call: no call runs in this chat"
            | "call: nobody to ring here"
            | "call: this meeting names no organizer" => "not_found",
            "call: nothing rings here" => "cancelled",
            _ => "connect_failed",
        },
        _ => "connect_failed",
    };
    voice.over_early(reason).await;
}

/// How a call of a thread's own goes: joined, started in a channel, or placed in a
/// group chat ringing its people.
pub enum Joining {
    Meeting(calling::MeetingJoin),
    Channel,
    Ring(Vec<String>),
}

/// A call Teams took, as [`running::carry`] takes it over.
struct Running {
    identity: Identity,
    created: Value,
    test: bool,
    layout: sdp::Layout,
    /// Whether the other side took the call already: one answered here.
    answered: bool,
    /// Its links, once Teams said.
    leg: calling::LegLinks,
    media_leg: Option<String>,
    /// How many people it rings.
    invited: usize,
    other: Option<Other>,
    handover: Option<Handover>,
}

impl Running {
    fn placed(identity: Identity, created: Value, layout: sdp::Layout, invited: usize) -> Self {
        Running {
            identity,
            created,
            test: false,
            layout,
            answered: false,
            leg: calling::LegLinks::default(),
            media_leg: None,
            invited,
            other: None,
            handover: None,
        }
    }
}

/// The one person a call is placed to or answered from, as this side knew them
/// before Teams' list of who is in it.
struct Other {
    mri: Option<String>,
    name: Option<String>,
}

/// The call this one was transferred from, kept until this one is taken.
struct Handover {
    /// Where the transfer's outcome is told.
    completion: Option<String>,
    leave: Option<String>,
    from: Identity,
}

/// How far taking a call went when it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Not in the call.
    Attach,
    /// In it, then out again, whatever ran before left as it was.
    Offer,
    /// In it, then out again, the voice session's connection given over to it.
    Media,
}

#[derive(Debug)]
pub struct Refused {
    pub error: RestError,
    pub step: Step,
}

fn debugging() -> bool {
    std::env::var("RV_CALL_DEBUG").as_deref() == Ok("1")
}

async fn call_route(teams: &TeamsSync) -> Result<String, RestError> {
    let deadline = tokio::time::Instant::now() + ROUTE_WAIT;
    loop {
        if let Some(route) = teams.call_route() {
            return Ok(route);
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(RestError::incomplete("call: socket not registered"));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// What this side's offers and answers say it sends: the camera as the window
/// asked, a screen once there is a picture of it.
fn sending(voice: &VoiceController) -> sdp::Sending {
    let snapshot = voice.snapshot();
    let captured = snapshot.share_accepted || snapshot.local().is_some_and(|p| p.screen);
    sdp::Sending { camera: snapshot.camera, screen: snapshot.sharing && captured }
}

/// What the sidecar sends now, its track on: what a group call tells Teams.
fn sent(voice: &VoiceController) -> sdp::Sending {
    let snapshot = voice.snapshot();
    let local = snapshot.local();
    sdp::Sending {
        camera: local.is_some_and(|p| p.camera),
        screen: snapshot.sharing && local.is_some_and(|p| p.screen),
    }
}

#[derive(Clone)]
struct Identity {
    mri: String,
    name: String,
    endpoint: String,
    participant: String,
    route: String,
    random: String,
    /// The `x-microsoft-skype-chain-id` of every request of this call.
    chain: String,
    sdp_type: String,
}

impl Identity {
    fn new(mri: &str, name: &str, route: String, participant: Option<String>) -> Self {
        Identity {
            mri: mri.to_owned(),
            name: name.to_owned(),
            endpoint: calling::random_id(),
            participant: participant.unwrap_or_else(calling::random_id),
            route,
            random: calling::random_id(),
            chain: calling::random_id(),
            sdp_type: calling::SDP_TYPE.to_owned(),
        }
    }

    /// Who calls and where its pushes go, which a call taking this one's place keeps.
    fn line(&self) -> (&str, &str, String) {
        (&self.mri, &self.name, self.route.clone())
    }

    /// Goes on in the dialect the other side's last SDP named.
    fn speak(&mut self, sdp_type: Option<String>) {
        if let Some(named) = sdp_type {
            self.sdp_type = named;
        }
    }

    fn caller(&self) -> Caller<'_> {
        Caller {
            mri: &self.mri,
            name: &self.name,
            endpoint: &self.endpoint,
            participant: &self.participant,
            surl: &self.route,
            random: &self.random,
            client: calling::CLIENT,
            sdp_type: &self.sdp_type,
        }
    }
}

/// Teams' media relays, as its web client gives them to its peer connection,
/// for a network that lets the media out no other way; none when they cannot be had.
async fn relays(teams: &TeamsSync, record: &CallRecord) -> Vec<IceServerSpec> {
    let tokens = match tokio::time::timeout(RELAYS, teams.service.relay_tokens()).await {
        Ok(Ok(tokens)) => tokens,
        Ok(Err(e)) => {
            eprintln!("Teams call: relays: {}", e.message);
            record.step("relays", &[outcome::<()>(&Err(e))]);
            return Vec::new();
        }
        Err(_) => {
            eprintln!("Teams call: relays: no answer in time");
            record.step("relays", &[Fact::Word("none in time")]);
            return Vec::new();
        }
    };
    let servers: Vec<IceServerSpec> = calling::relay_servers(&tokens)
        .into_iter()
        .map(|r| IceServerSpec { urls: r.urls, username: r.username, credential: r.credential })
        .collect();
    record.step("relays", &[Fact::Count("obtained", servers.len() as i64)]);
    servers
}

/// The candidates this side gathered, then those its SDP for Teams carries.
fn record_candidates(record: &CallRecord, gathered: &str, sent: &str) {
    record.step("candidates gathered", &candidates(gathered));
    record.step("candidates sent", &candidates(sent));
}

fn engine_failed(record: &CallRecord, error: VoiceError) -> RestError {
    record.step("media engine", &[Fact::Word(error.code())]);
    RestError::incomplete(&format!("call: {error}"))
}

/// The call given up because this side left before Teams took it.
async fn called_off(voice: &VoiceController) -> RestError {
    voice.call_off().await;
    RestError::incomplete("call: left")
}

/// Tells Teams this side leaves the conversation `created` describes.
async fn leave(teams: &TeamsSync, identity: &Identity, created: &Value) {
    if let Some(link) = created.pointer("/links/leave").and_then(Value::as_str) {
        let _ = teams.service.calling_post(link, &identity.chain, &calling::leave_call(&identity.caller())).await;
    }
}

/// The media sections a call's first offer carries.
struct Sections {
    data_channel: Option<&'static str>,
    receive_videos: usize,
    video_up_front: bool,
}

/// Opens the voice session of a call placed here and gives its first offer.
async fn first_offer(
    teams: &TeamsSync,
    voice: &VoiceController,
    label: &str,
    endpoint: &str,
    sections: Sections,
    (record, attempt): (&CallRecord, Attempt),
) -> Result<String, RestError> {
    let Some(relays) = voice.unless_left(attempt, relays(teams, record)).await else {
        return Err(called_off(voice).await);
    };
    voice.record_next(record);
    let Sections { data_channel, receive_videos, video_up_front } = sections;
    voice
        .connect_external(label, endpoint, data_channel, receive_videos, video_up_front, relays)
        .await
        .map_err(|e| engine_failed(record, e))?;
    match voice.unless_left(attempt, voice.local_offer()).await {
        None => Err(called_off(voice).await),
        Some(None) => {
            let error = RestError::incomplete("call: no offer");
            failed(voice, attempt, &error).await;
            Err(error)
        }
        Some(Some(offer)) => Ok(offer),
    }
}

impl Session {
    /// Places a call on `voice`: `Ok` once Teams took it, the call then running
    /// on its own until it ends or the voice session is left. An error leaves
    /// nothing running, for the caller to open the web page instead, unless this
    /// side left meanwhile, which calls it off at any point.
    pub async fn place_teams_call(
        self: &Arc<Self>,
        voice: &VoiceController,
        target: Target,
        label: &str,
    ) -> Result<(), RestError> {
        let attempt = voice.attempt();
        let ringing = match &target {
            Target::Incoming(rid) => self.teams_ringing.lock().unwrap().remove(rid),
            _ => None,
        };
        let voice = self.teams_calls.prepare(voice, ringing.as_ref().and_then(|ringing| ringing.replace.clone()));
        let record = match (ringing, &target) {
            (Some(ringing), _) => ringing.record,
            (None, Target::Incoming(_)) => CallRecord::begin(Direction::Incoming),
            (None, _) => CallRecord::begin(Direction::Outgoing),
        };
        let placed = self.place_recorded_call(&voice, target, label, (&record, attempt)).await;
        if let Err(e) = &placed {
            if voice.left(attempt) {
                record.end(By::User, "left", None);
            } else {
                record.step("not placed", &[outcome::<()>(&Err(e.clone()))]);
                record.end(By::App, "connect_failed", None);
            }
        }
        placed
    }

    async fn place_recorded_call(
        self: &Arc<Self>,
        voice: &VoiceController,
        target: Target,
        label: &str,
        (record, attempt): (&CallRecord, Attempt),
    ) -> Result<(), RestError> {
        let Backend::Teams(teams) = self.backend() else { return Err(RestError::incomplete("call: not Teams")) };
        let Some(route) = voice.unless_left(attempt, call_route(teams)).await else {
            return Err(called_off(voice).await);
        };
        let route = route?;
        record.step("address", &[Fact::Word("ready")]);
        if let Target::Incoming(rid) = &target {
            if !matches!(teams.call_targets(rid), Some((_, Some(_)))) {
                return self.answer_teams_call(voice, rid, route, label, (record, attempt)).await;
            }
            self.teams_answerable.lock().unwrap().remove(rid);
        }
        let target = match target {
            Target::Incoming(rid) => Target::Join(rid),
            other => other,
        };
        if let Target::Room(rid) | Target::Join(rid) = &target {
            if teams.thread_call(rid) {
                let joining = self.thread_joining(rid).await?;
                return join(teams, voice, label, rid, joining, self.line(route, record, attempt)).await;
            }
            if let Some((people, Some(_))) = teams.call_targets(rid) {
                let running = match teams.meeting_roster(rid).await {
                    Ok(doc) => calling::running_call(&doc, rid, self.teams_tenant()),
                    Err(e) if matches!(target, Target::Join(_)) => return Err(e),
                    Err(_) => None,
                };
                let joining = match running {
                    Some(join) => Joining::Meeting(join),
                    None if matches!(target, Target::Join(_)) => {
                        return Err(RestError::incomplete("call: no call runs in this chat"));
                    }
                    None => Joining::Ring(people),
                };
                return join(teams, voice, label, rid, joining, self.line(route, record, attempt)).await;
            }
        }
        let (to, thread) = match &target {
            Target::Incoming(_) => unreachable!("answered or joined above"),
            Target::TestCall => (Vec::new(), None),
            Target::People(people) => (people.clone(), None),
            Target::Room(rid) | Target::Join(rid) => {
                teams.call_targets(rid).ok_or_else(|| RestError::incomplete("call: nobody to ring here"))?
            }
        };
        let kind = match to.as_slice() {
            _ if target == Target::TestCall => "test call",
            [one] if one.starts_with(PHONE) => "phone",
            [_] => "1:1",
            _ => "group",
        };
        record.step("rings", &[Fact::Word(kind)]);
        let line = self.line(route, record, attempt);
        ring(teams, voice, label, &to, thread.as_deref(), target == Target::TestCall, line).await
    }
}

/// Who calls, where Teams pushes a call's news to them, and those pushes.
pub struct Line {
    pub mri: String,
    pub name: String,
    pub route: String,
    pub pushes: tokio::sync::broadcast::Receiver<(tokio::time::Instant, Value)>,
    pub record: CallRecord,
    /// Taken before anything was asked for this call.
    pub attempt: Attempt,
}

/// Rings these people, in a chat's `thread` when it has one, on `voice`; or with
/// `test` Microsoft's Test Call bot. An error leaves nothing running.
pub async fn ring(
    teams: &Arc<TeamsSync>,
    voice: &VoiceController,
    label: &str,
    to: &[String],
    thread: Option<&str>,
    test: bool,
    line: Line,
) -> Result<(), RestError> {
    let endings = line.pushes.resubscribe();
    let identity = Identity::new(&line.mri, &line.name, line.route, None);
    let record = line.record;
    let sections = Sections { data_channel: None, receive_videos: 0, video_up_front: false };
    let offer = first_offer(teams, voice, label, &identity.endpoint, sections, (&record, line.attempt)).await?;
    let mut layout = sdp::Layout::default();
    let sent = sdp::teams_offer(&offer, sending(voice), &mut layout);
    record_candidates(&record, &offer, &sent);
    let body = calling::place_call(&identity.caller(), to, thread, &sent, &calling::random_id());
    let created = teams.service.calling_post(calling::EPCONV, &identity.chain, &body).await;
    record.step("call request", &[outcome(&created)]);
    let created = match created {
        Ok(created) => created,
        Err(e) => {
            failed(voice, line.attempt, &e).await;
            return Err(e);
        }
    };
    let other = match to {
        [mri] => Some(Other { mri: Some(mri.clone()), name: Some(label.to_owned()) }),
        _ => None,
    };
    let running = Running { test, other, ..Running::placed(identity, created, layout, to.len()) };
    tokio::spawn(carry(teams.clone(), voice.clone(), running, line.pushes, endings, record));
    Ok(())
}

impl Session {
    fn line(&self, route: String, record: &CallRecord, attempt: Attempt) -> Line {
        Line {
            mri: self.info.user_id.clone(),
            name: self.info.username.clone(),
            route,
            pushes: self.teams_call_pushes.subscribe(),
            record: record.clone(),
            attempt,
        }
    }

    /// A channel's or a meeting chat's call: the one running in the thread, else
    /// its meeting; a channel with neither starts one.
    async fn thread_joining(&self, rid: &str) -> Result<Joining, RestError> {
        let Backend::Teams(teams) = self.backend() else { return Err(RestError::incomplete("call: not Teams")) };
        let thread = teams.meeting_roster(rid).await?;
        match calling::meeting_join(&thread, rid, self.teams_tenant()).or_else(|| teams.invitation(rid)) {
            Some(join) => Ok(Joining::Meeting(join)),
            None if teams.team_of(rid).is_some() => Ok(Joining::Channel),
            None => Err(RestError::incomplete("call: this meeting names no organizer")),
        }
    }
}

/// Joins or starts a call of a thread's own on `voice`, carried as Teams' web
/// client carries one through its media server: a data channel and a section
/// per video shown. An error leaves nothing running.
pub async fn join(
    teams: &Arc<TeamsSync>,
    voice: &VoiceController,
    label: &str,
    rid: &str,
    joining: Joining,
    line: Line,
) -> Result<(), RestError> {
    let endings = line.pushes.resubscribe();
    let identity = Identity::new(&line.mri, &line.name, line.route, None);
    let (record, attempt) = (&line.record, line.attempt);
    let kind = match joining {
        Joining::Meeting(_) => "joins the running call or meeting",
        Joining::Channel => "starts a channel call",
        Joining::Ring(_) => "rings a group",
    };
    record.step("group call", &[Fact::Word(kind)]);
    let sections =
        Sections { data_channel: Some(datachannel::LABEL), receive_videos: GROUP_RECEIVERS, video_up_front: true };
    let gathered = first_offer(teams, voice, label, &identity.endpoint, sections, (record, attempt)).await?;
    let mut layout = sdp::Layout::group();
    let offer = sdp::teams_offer(&gathered, sending(voice), &mut layout);
    record_candidates(record, &gathered, &offer);
    let described = |mut body: Value| {
        calling::describe_media(&mut body, sdp::media_descriptions(&layout, sdp::Sending::default()));
        body
    };
    let (chain, caller) = (identity.chain.as_str(), identity.caller());
    let created = match &joining {
        Joining::Meeting(join) => {
            match teams.service.calling_post(calling::EPCONV, chain, &calling::join_meeting(&caller, join)).await {
                Ok(conversation) if voice.left(attempt) => {
                    leave(teams, &identity, &conversation).await;
                    Err(called_off(voice).await)
                }
                Ok(conversation) => match conversation.get("conversationController").and_then(Value::as_str) {
                    Some(controller) => {
                        let body = described(calling::join_meeting_call(&caller, join, &offer));
                        teams.service.calling_post(controller, chain, &body).await
                    }
                    None => Err(RestError::incomplete("call: the meeting's conversation has no controller")),
                },
                Err(e) => Err(e),
            }
        }
        Joining::Channel => {
            let body = described(calling::start_channel_call(&caller, rid, &offer));
            teams.service.calling_post(calling::EPCONV, chain, &body).await
        }
        Joining::Ring(people) => {
            let body = described(calling::place_call(&caller, people, Some(rid), &offer, &calling::random_id()));
            teams.service.calling_post(calling::EPCONV, chain, &body).await
        }
    };
    record.step("call request", &[outcome(&created)]);
    let created = match created {
        Ok(created) => created,
        Err(e) => {
            failed(voice, line.attempt, &e).await;
            return Err(e);
        }
    };
    if debugging() {
        let how = if matches!(joining, Joining::Meeting(_)) { "joined the call of" } else { "started a call in" };
        eprintln!("teams call: {how} {rid}");
    }
    let invited = if let Joining::Ring(people) = &joining { people.len() } else { 0 };
    if invited > 0 {
        voice.call_progress(Some(calling::Progress::Ringing));
    }
    let running = Running::placed(identity, created, layout, invited);
    tokio::spawn(carry(teams.clone(), voice.clone(), running, line.pushes, endings, line.record.clone()));
    Ok(())
}

/// A pushed document's shape, for `RV_CALL_DEBUG=1`: no content but its numbers and
/// the words that name what it is.
fn shape(v: &Value, depth: usize) -> String {
    match v {
        Value::Object(o) if depth > 0 => {
            let parts: Vec<String> = o
                .iter()
                .map(|(k, c)| match c.as_str() {
                    Some(word) if matches!(k.as_str(), "type" | "phrase" | "reason" | "status") => {
                        format!("{k}: {word}")
                    }
                    _ => format!("{k}: {}", shape(c, depth - 1)),
                })
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
        Value::Object(o) => format!("{{{}}}", o.len()),
        Value::Array(a) => match a.first() {
            Some(first) if depth > 0 => format!("[{}: {}]", a.len(), shape(first, depth - 1)),
            _ => format!("[{}]", a.len()),
        },
        Value::String(s) => format!("s{}", s.len()),
        other => other.to_string(),
    }
}

impl Session {
    /// Answers the call ringing in `rid` on `voice`, which then runs as a placed one
    /// does. An error leaves nothing running, and the ring still to be answered.
    async fn answer_teams_call(
        self: &Arc<Self>,
        voice: &VoiceController,
        rid: &str,
        route: String,
        label: &str,
        (record, attempt): (&CallRecord, Attempt),
    ) -> Result<(), RestError> {
        let Backend::Teams(teams) = self.backend() else { return Err(RestError::incomplete("call: not Teams")) };
        let ring = self
            .teams_answerable
            .lock()
            .unwrap()
            .remove(rid)
            .ok_or_else(|| RestError::incomplete("call: nothing rings here"))?;
        let line = self.line(route, record, attempt);
        if let Err(Refused { error, step }) = pick_up(teams, voice, label, &ring.2, line).await {
            if step == Step::Attach {
                self.teams_answerable.lock().unwrap().entry(rid.to_owned()).or_insert(ring);
            }
            return Err(error);
        }
        self.finish_ring(&ring.0, false);
        Ok(())
    }
}

/// Answers a ringing call on `voice`. A caller who gave up meanwhile is no error
/// but a call over, which `voice` says: trying another way would ring them.
pub async fn pick_up(
    teams: &Arc<TeamsSync>,
    voice: &VoiceController,
    label: &str,
    ring: &Answering,
    line: Line,
) -> Result<(), Refused> {
    let endings = line.pushes.resubscribe();
    let record = line.record;
    match take_call(teams, voice, ring, (&line.mri, &line.name, line.route), Some(label), (&record, line.attempt)).await
    {
        Ok(running) => {
            if debugging() {
                eprintln!("teams call: answered");
            }
            tokio::spawn(carry(teams.clone(), voice.clone(), running, line.pushes, endings, record));
            Ok(())
        }
        Err(refused) if matches!(refused.error.status, 404 | 412 | 487) => {
            record.end(By::Teams, "cancelled", None);
            voice.over_early("cancelled").await;
            Ok(())
        }
        Err(refused) => {
            if refused.step == Step::Media {
                failed(voice, line.attempt, &refused.error).await;
            }
            Err(refused)
        }
    }
}

/// Takes the call `answer` invites to: attaches a new endpoint to it, answers
/// its offer through the sidecar and accepts it. With a `label` on a new voice
/// session, else on the running one's, whose connection this call takes over.
async fn take_call(
    teams: &TeamsSync,
    voice: &VoiceController,
    answer: &Answering,
    (mri, name, route): (&str, &str, String),
    label: Option<&str>,
    (record, attempt): (&CallRecord, Attempt),
) -> Result<Running, Refused> {
    let mut identity = Identity::new(mri, name, route, answer.participant.clone());
    let body = calling::attach_call(&identity.caller(), &answer.conversation, answer.offer.is_some());
    let attached = teams.service.calling_post(&answer.attach, &identity.chain, &body).await;
    record.step("attach", &[outcome(&attached)]);
    let attached = attached.map_err(|error| Refused { error, step: Step::Attach })?;
    let created = calling::attached(&attached)
        .ok_or_else(|| Refused { error: RestError::incomplete("call: attach answered nothing"), step: Step::Attach })?;
    let offer = answer
        .offer
        .clone()
        .or_else(|| offered(attached.pointer("/callInvitation/mediaContent").unwrap_or(&Value::Null)));
    let mut step = Step::Offer;
    match accept(teams, voice, offer, &mut identity, &created, (label, record, attempt), &mut step).await {
        Ok((layout, leg, media_leg)) => {
            let other = label.map(|label| Other { mri: None, name: Some(label.to_owned()) });
            Ok(Running { answered: true, leg, media_leg, other, ..Running::placed(identity, created, layout, 0) })
        }
        Err(error) => {
            leave(teams, &identity, &created).await;
            Err(Refused { error, step })
        }
    }
}

async fn accept(
    teams: &TeamsSync,
    voice: &VoiceController,
    offer: Option<Offer>,
    identity: &mut Identity,
    created: &Value,
    (label, record, attempt): (Option<&str>, &CallRecord, Attempt),
    step: &mut Step,
) -> Result<(sdp::Layout, calling::LegLinks, Option<String>), RestError> {
    let refused = RestError::incomplete;
    let offer = offer.ok_or_else(|| refused("call: no offer to answer"))?;
    let acceptance = created
        .pointer("/links/acceptance")
        .and_then(Value::as_str)
        .ok_or_else(|| refused("call: no acceptance link"))?;
    identity.speak(offer.sdp_type);
    let group = sdp::from_media_server(&offer.sdp);
    let mut layout = if group { sdp::Layout::group() } else { sdp::Layout::default() };
    let plain = sdp::plain_offer(&offer.sdp, &mut layout).ok_or_else(|| refused("call: an offer without audio"))?;
    if let Some(label) = label {
        let progress = async {
            if !group && let Some(link) = created.pointer("/links/progress").and_then(Value::as_str) {
                let body = calling::ringing(&identity.caller());
                let send = teams.service.calling_post(link, &identity.chain, &body);
                let _ = tokio::time::timeout(Duration::from_secs(1), send).await;
            }
        };
        let prepared = async { tokio::join!(relays(teams, record), progress).0 };
        let Some(relays) = voice.unless_left(attempt, prepared).await else {
            return Err(called_off(voice).await);
        };
        voice.record_next(record);
        voice
            .connect_external_answering(label, &identity.endpoint, relays)
            .await
            .map_err(|e| engine_failed(record, e))?;
    }
    *step = Step::Media;
    let answered = async {
        if group || label.is_none() {
            voice.answer_fresh_offer(&plain, group.then_some(datachannel::LABEL)).await
        } else {
            voice.answer_remote_offer(&plain).await
        }
    };
    let Some(answered) = voice.unless_left(attempt, answered).await else {
        return Err(called_off(voice).await);
    };
    let local = answered.ok_or_else(|| refused("call: no answer"))?;
    let sending = sending(voice);
    let sent = sdp::teams_answer(&local, &offer.sdp, sending, &layout);
    record_candidates(record, &local, &sent);
    let modalities = sdp::modalities(&layout, sending);
    let body = calling::accept_call(&identity.caller(), &sent, offer.media_leg.as_deref(), &modalities);
    let acknowledged = teams.service.calling_post(acceptance, &identity.chain, &body).await;
    record.step("acceptance", &[outcome(&acknowledged)]);
    let acknowledged = acknowledged?;
    let mut leg = calling::LegLinks::of(created);
    leg.take(calling::LegLinks::of(&acknowledged));
    Ok((layout, leg, offer.media_leg))
}

/// Calls whom a transfer names in place of the running call, which is left once
/// they take the new one.
async fn follow_transfer(
    teams: &TeamsSync,
    voice: &VoiceController,
    transfer: &calling::Transfer,
    from: &Identity,
    leave: Option<String>,
    (record, attempt): (&CallRecord, Attempt),
) -> Result<Running, Refused> {
    let identity = Identity::new(&from.mri, &from.name, from.route.clone(), None);
    if let Some(link) = &transfer.acceptance {
        teams
            .service
            .calling_post(link, &from.chain, &calling::transfer_accepted())
            .await
            .map_err(|error| Refused { error, step: Step::Attach })?;
    }
    let placed = async {
        let offer = voice
            .unless_left(attempt, voice.new_offer())
            .await
            .flatten()
            .ok_or_else(|| RestError::incomplete("call: no offer"))?;
        let mut layout = sdp::Layout::default();
        let sent = sdp::teams_offer(&offer, sending(voice), &mut layout);
        record_candidates(record, &offer, &sent);
        let body = calling::place_transferred(&identity.caller(), transfer, &sent, &calling::random_id());
        let created = teams.service.calling_post(calling::EPCONV, &identity.chain, &body).await;
        record.step("transferred call request", &[outcome(&created)]);
        Ok((created?, layout))
    };
    match placed.await {
        Ok((created, layout)) => {
            let handover = Handover { completion: transfer.completion.clone(), leave, from: from.clone() };
            let other = Some(Other { mri: Some(transfer.target.clone()), name: None });
            Ok(Running { handover: Some(handover), other, ..Running::placed(identity, created, layout, 1) })
        }
        Err(error) => {
            if let Some(link) = &transfer.completion {
                let body = calling::transfer_completed(calling::TRANSFER_FAILED);
                let _ = teams.service.calling_post(link, &from.chain, &body).await;
            }
            Err(Refused { error, step: Step::Media })
        }
    }
}

/// `RV_CALL_DEBUG=1`: the shape of a ring: where its offer and links are.
pub(crate) fn debug_ring(envelope: &Value) {
    if !debugging() {
        return;
    }
    let body = calling::pushed_body(envelope);
    eprintln!("teams call: ring push {}", shape(&body, 1));
    for key in ["gp", "cp"] {
        if let Some(inner) = body.get(key).and_then(Value::as_str).and_then(calling::decode_push_part) {
            eprintln!("teams call: ring {key} {}", shape(&inner, 5));
        }
    }
}
