//! A Teams call the app carries itself (brain/architecture/native-calls.md): this
//! side speaks Teams' signalling over the account's tokens and socket, the voice
//! sidecar offers and carries the media, the cameras and shared screens included.

use std::sync::Arc;
use std::time::Duration;

use rv_voice_protocol::IceServerSpec;
use serde_json::Value;

use crate::session::Session;
use crate::sync::Backend;
use crate::teams::calling::{self, Caller};
use crate::teams::datachannel;
use crate::teams::sdp;
use crate::teams::sync::TeamsSync;
use crate::voice::VoiceController;
use rv_provider::rest::RestError;

mod running;

use running::drive;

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

/// How a call of a thread's own goes: joined, started in a channel, or placed in a
/// group chat ringing its people.
enum Joining {
    Meeting(calling::MeetingJoin),
    Channel,
    Ring(Vec<String>),
}

/// What a call's media negotiated so far, as [`drive`] takes it over.
struct Media {
    layout: sdp::Layout,
    /// Whether the other side took the call already: one answered here.
    answered: bool,
    /// Where this side's own new offers go, once Teams said.
    renegotiation: Option<String>,
    media_leg: Option<String>,
}

impl Media {
    fn new(layout: sdp::Layout) -> Self {
        Media { layout, answered: false, renegotiation: None, media_leg: None }
    }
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

/// What this side sends now, as the window asked.
fn sending(voice: &VoiceController) -> sdp::Sending {
    let snapshot = voice.snapshot();
    sdp::Sending { camera: snapshot.camera, screen: snapshot.sharing }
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

struct Identity {
    mri: String,
    name: String,
    endpoint: String,
    participant: String,
    route: String,
    random: String,
    /// The `x-microsoft-skype-chain-id` of every request of this call.
    chain: String,
}

impl Identity {
    fn caller(&self) -> Caller<'_> {
        Caller {
            mri: &self.mri,
            name: &self.name,
            endpoint: &self.endpoint,
            participant: &self.participant,
            surl: &self.route,
            random: &self.random,
            client: calling::CLIENT,
        }
    }
}

impl Session {
    /// Teams' media relays, as its web client gives them to its peer connection,
    /// for a network that lets the media out no other way; none when they cannot be had.
    async fn teams_relays(&self) -> Vec<IceServerSpec> {
        let Backend::Teams(teams) = self.backend() else { return Vec::new() };
        let tokens = match tokio::time::timeout(RELAYS, teams.service.relay_tokens()).await {
            Ok(Ok(tokens)) => tokens,
            Ok(Err(e)) => {
                eprintln!("Teams call: relays: {}", e.message);
                return Vec::new();
            }
            Err(_) => {
                eprintln!("Teams call: relays: no answer in time");
                return Vec::new();
            }
        };
        calling::relay_servers(&tokens)
            .into_iter()
            .map(|r| IceServerSpec { urls: r.urls, username: r.username, credential: r.credential })
            .collect()
    }

    /// Places a call on `voice`: `Ok` once Teams took it, the call then running
    /// on its own until it ends or the voice session is left. An error leaves
    /// nothing running, for the caller to open the web page instead.
    pub async fn place_teams_call(
        self: &Arc<Self>,
        voice: &VoiceController,
        target: Target,
        label: &str,
    ) -> Result<(), RestError> {
        let Backend::Teams(teams) = self.backend() else { return Err(RestError::incomplete("call: not Teams")) };
        let route = call_route(teams).await?;
        if let Target::Incoming(rid) = &target {
            if !matches!(teams.call_targets(rid), Some((_, Some(_)))) {
                return self.answer_teams_call(voice, rid, route, label).await;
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
                return self.join_thread_call(voice, rid, route, label, joining).await;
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
                return self.join_thread_call(voice, rid, route, label, joining).await;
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
        let identity = Identity {
            mri: self.info.user_id.clone(),
            name: self.info.username.clone(),
            endpoint: calling::random_id(),
            participant: calling::random_id(),
            route,
            random: calling::random_id(),
            chain: calling::random_id(),
        };
        let relays = self.teams_relays().await;
        voice
            .connect_external(label, &identity.endpoint, None, 0, false, relays)
            .await
            .map_err(|e| RestError::incomplete(&format!("call: {e}")))?;
        let Some(offer) = voice.local_offer().await else {
            voice.disconnect().await;
            return Err(RestError::incomplete("call: no offer"));
        };
        let chain = identity.chain.clone();
        let mut pushes = self.teams_call_pushes.subscribe();
        let mut layout = sdp::Layout::default();
        let body = calling::place_call(
            &identity.caller(),
            &to,
            thread.as_deref(),
            &sdp::teams_offer(&offer, sending(voice), &mut layout),
            &calling::random_id(),
        );
        let created = match teams.service.calling_post(calling::EPCONV, &chain, &body).await {
            Ok(created) => created,
            Err(e) => {
                voice.disconnect().await;
                return Err(e);
            }
        };
        let session = self.clone();
        let voice = voice.clone();
        tokio::spawn(async move {
            let (test, mut identity) = (target == Target::TestCall, identity);
            drive(&session, &voice, &mut identity, &created, test, Media::new(layout), &mut pushes).await;
        });
        Ok(())
    }
}

impl Session {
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

    /// Joins or starts a call of a thread's own on `voice`, carried as Teams' web
    /// client carries one through its media server: a data channel and a section
    /// per video shown. An error leaves nothing running.
    async fn join_thread_call(
        self: &Arc<Self>,
        voice: &VoiceController,
        rid: &str,
        route: String,
        label: &str,
        joining: Joining,
    ) -> Result<(), RestError> {
        let Backend::Teams(teams) = self.backend() else { return Err(RestError::incomplete("call: not Teams")) };
        let identity = Identity {
            mri: self.info.user_id.clone(),
            name: self.info.username.clone(),
            endpoint: calling::random_id(),
            participant: calling::random_id(),
            route,
            random: calling::random_id(),
            chain: calling::random_id(),
        };
        let relays = self.teams_relays().await;
        voice
            .connect_external(label, &identity.endpoint, Some(datachannel::LABEL), GROUP_RECEIVERS, true, relays)
            .await
            .map_err(|e| RestError::incomplete(&format!("call: {e}")))?;
        let Some(offer) = voice.local_offer().await else {
            voice.disconnect().await;
            return Err(RestError::incomplete("call: no offer"));
        };
        let mut layout = sdp::Layout::group();
        let offer = sdp::teams_offer(&offer, sending(voice), &mut layout);
        let described = |mut body: Value| {
            calling::describe_media(&mut body, sdp::media_descriptions(&layout, sdp::Sending::default()));
            body
        };
        let (chain, caller) = (identity.chain.as_str(), identity.caller());
        let mut pushes = self.teams_call_pushes.subscribe();
        let created = match &joining {
            Joining::Meeting(join) => {
                match teams.service.calling_post(calling::EPCONV, chain, &calling::join_meeting(&caller, join)).await {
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
        let created = match created {
            Ok(created) => created,
            Err(e) => {
                voice.disconnect().await;
                return Err(e);
            }
        };
        if std::env::var("RV_CALL_DEBUG").as_deref() == Ok("1") {
            let how = if matches!(joining, Joining::Meeting(_)) { "joined the call of" } else { "started a call in" };
            eprintln!("teams call: {how} {rid}");
        }
        let session = self.clone();
        let voice = voice.clone();
        tokio::spawn(async move {
            let mut identity = identity;
            drive(&session, &voice, &mut identity, &created, false, Media::new(layout), &mut pushes).await;
        });
        Ok(())
    }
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
    /// Answers the call ringing in `rid` on `voice`: attaches this endpoint to it,
    /// answers its offer through the sidecar and accepts it; then the call runs as a
    /// placed one does. An error leaves nothing running.
    async fn answer_teams_call(
        self: &Arc<Self>,
        voice: &VoiceController,
        rid: &str,
        route: String,
        label: &str,
    ) -> Result<(), RestError> {
        let Backend::Teams(teams) = self.backend() else { return Err(RestError::incomplete("call: not Teams")) };
        let (call_id, _caller, answer) = self
            .teams_answerable
            .lock()
            .unwrap()
            .remove(rid)
            .ok_or_else(|| RestError::incomplete("call: nothing rings here"))?;
        let identity = Identity {
            mri: self.info.user_id.clone(),
            name: self.info.username.clone(),
            endpoint: calling::random_id(),
            participant: calling::random_id(),
            route,
            random: calling::random_id(),
            chain: calling::random_id(),
        };
        let chain = identity.chain.clone();
        let mut pushes = self.teams_call_pushes.subscribe();
        let attached = teams
            .service
            .calling_post(&answer.attach, &chain, &calling::attach_call(&identity.caller(), &answer.conversation))
            .await?;
        let created =
            calling::attached(&attached).ok_or_else(|| RestError::incomplete("call: attach answered nothing"))?;
        let acceptance = created
            .pointer("/links/acceptance")
            .and_then(Value::as_str)
            .ok_or_else(|| RestError::incomplete("call: no acceptance link"))?
            .to_owned();
        let group = sdp::from_media_server(&answer.offer);
        let mut layout = if group { sdp::Layout::group() } else { sdp::Layout::default() };
        let Some(plain) = sdp::plain_offer(&answer.offer, &mut layout) else {
            return Err(RestError::incomplete("call: an offer without audio"));
        };
        let relays = self.teams_relays().await;
        voice
            .connect_external_answering(label, &identity.endpoint, relays)
            .await
            .map_err(|e| RestError::incomplete(&format!("call: {e}")))?;
        let answered = if group {
            voice.answer_fresh_offer(&plain, Some(datachannel::LABEL)).await
        } else {
            voice.answer_remote_offer(&plain).await
        };
        let Some(local) = answered else {
            voice.disconnect().await;
            return Err(RestError::incomplete("call: no answer"));
        };
        let sending = sending(voice);
        let body = calling::accept_call(
            &identity.caller(),
            &sdp::teams_answer(&local, &answer.offer, sending, &layout),
            answer.media_leg.as_deref(),
            &sdp::modalities(&layout, sending),
        );
        let acknowledged = match teams.service.calling_post(&acceptance, &chain, &body).await {
            Ok(acknowledged) => acknowledged,
            Err(e) => {
                voice.disconnect().await;
                return Err(e);
            }
        };
        let media = Media {
            layout,
            answered: true,
            renegotiation: calling::renegotiation_link(&acknowledged),
            media_leg: answer.media_leg.clone(),
        };
        if std::env::var("RV_CALL_DEBUG").as_deref() == Ok("1") {
            eprintln!("teams call: answered {call_id}");
        }
        self.dismiss_call();
        let session = self.clone();
        let voice = voice.clone();
        tokio::spawn(async move {
            let mut identity = identity;
            drive(&session, &voice, &mut identity, &created, false, media, &mut pushes).await;
        });
        Ok(())
    }
}

/// `RV_CALL_DEBUG=1`: the shape of a ring: where its offer and links are.
pub(crate) fn debug_ring(envelope: &Value) {
    if std::env::var("RV_CALL_DEBUG").as_deref() != Ok("1") {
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
