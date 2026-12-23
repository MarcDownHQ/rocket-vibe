//! A Teams call once Teams took it: its pushes, its media's negotiations, who is in it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use rv_voice_protocol::{RemoteMember, RemoteVideo};
use serde_json::{Value, json};

use super::{Identity, Media, RINGING, SETTLED, sending, sent, shape};
use crate::session::Session;
use crate::sync::Backend;
use crate::teams::calling::{self, CallEvent, Caller, Source};
use crate::teams::datachannel::{self, Channel, Routing};
use crate::teams::sdp;
use crate::teams::sync::TeamsSync;
use crate::voice::VoiceController;
use rv_provider::rest::RestError;

/// A signalling step's failure, said: the call may die of it much later.
fn report(step: &str, outcome: Result<(), RestError>) {
    if let Err(e) = outcome {
        eprintln!("Teams call: {step}: {}", e.message);
    } else if std::env::var("RV_CALL_DEBUG").as_deref() == Ok("1") {
        eprintln!("teams call: {step} ok");
    }
}

/// Keeps the conversation's broker subscription, for as long as the call runs.
async fn hold_subscription(session: Arc<Session>, chain: String, first: String) {
    let Backend::Teams(teams) = session.backend() else { return };
    let mut url = first;
    let mut failures = 0u32;
    loop {
        match teams.service.calling_poll(&url, &chain).await {
            Ok(answer) => {
                failures = 0;
                if let Some(next) = calling::next_subscription(&answer) {
                    url = next;
                }
                if std::env::var("RV_CALL_DEBUG").as_deref() == Ok("1") {
                    eprintln!("teams call: broker answered {}", shape(&answer, 6));
                    if let Some(message) = answer.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()) {
                        let inner = serde_json::from_str(message).unwrap_or(Value::Null);
                        eprintln!("teams call: broker message {}", shape(&inner, 6));
                    }
                }
            }
            Err(e) => {
                failures += 1;
                eprintln!("Teams call: broker: {}", e.message);
                if failures > 5 {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
}

/// `RV_CALL_DEBUG=1`: what Teams pushes on a call, without its content.
fn debug(envelope: &Value, event: &CallEvent) {
    if std::env::var("RV_CALL_DEBUG").as_deref() != Ok("1") {
        return;
    }
    let url = envelope.get("url").and_then(Value::as_str).unwrap_or("");
    let path = url.split("callAgent/").nth(1).and_then(|t| t.splitn(3, '/').nth(2)).unwrap_or("");
    let body = calling::pushed_body(envelope);
    let keys: Vec<&str> = body.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
    let kind = match event {
        CallEvent::Accepted { .. } => "accepted",
        CallEvent::Ended { .. } => "ended",
        CallEvent::Negotiation { .. } => "negotiation",
        CallEvent::Roster(_) => "roster",
        CallEvent::Rejected { .. } => "rejected",
        CallEvent::Relinked(_) => "relinked",
        CallEvent::Retargeted { .. } => "retargeted",
        CallEvent::Other => "other",
    };
    eprintln!("teams call: push {path} -> {kind} {keys:?}");
}

/// A group call's media server, spoken to on the data channel: which video it
/// sends on which section.
struct Group {
    channel: Channel,
    routing: Routing,
    apply: Option<String>,
    control: Option<String>,
}

/// What a group call told Teams this side sends, and where it tells it.
struct Told {
    descriptions: String,
    capabilities: Option<String>,
    sharer: Option<String>,
    sent: sdp::Sending,
    request: u32,
    camera_described: bool,
    shares: u32,
}

impl Told {
    fn new(descriptions: String, capabilities: Option<String>, sharer: Option<String>) -> Self {
        Told {
            descriptions,
            capabilities,
            sharer,
            sent: sdp::Sending::default(),
            request: 1,
            camera_described: false,
            shares: 0,
        }
    }
}

/// Tells Teams each change of what this side sends in a group call, as its web
/// client does: the camera's capabilities before it first goes out, the sharer
/// before a share, then every section's direction.
async fn tell(
    teams: &TeamsSync,
    chain: &str,
    caller: &Caller<'_>,
    layout: &sdp::Layout,
    told: &mut Told,
    voice: &VoiceController,
) {
    for (step, label) in sdp::sending_steps(told.sent, sent(voice)) {
        if label == sdp::Label::Camera && step.camera && !told.camera_described {
            told.camera_described = true;
            if let (Some(link), Some(mid)) = (&told.capabilities, sdp::own_mid(layout, sdp::Label::Camera)) {
                let body = calling::camera_capabilities(mid, 1);
                report("camera's capabilities", teams.service.calling_post(link, chain, &body).await.map(|_| ()));
            }
        }
        if label == sdp::Label::Screen
            && step.screen
            && let Some(link) = &told.sharer
        {
            told.shares += 1;
            let body = calling::screen_sharer(caller, told.shares);
            report("screen sharer", teams.service.calling_post(link, chain, &body).await.map(|_| ()));
        }
        told.request += 1;
        let descriptions = sdp::media_descriptions(layout, step);
        let body = calling::update_media_descriptions(caller, descriptions, label == sdp::Label::Screen, told.request);
        let result = teams.service.calling_post(&told.descriptions, chain, &body).await.map(|_| ());
        let refused = label == sdp::Label::Screen && step.screen && result.is_err();
        report("media descriptions", result);
        if refused {
            voice.screen_failed().await;
            return;
        }
        told.sent = step;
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
        let live = |streams: &[Source]| streams.iter().any(|s| s.screen && s.live);
        match (live(before), live(after)) {
            (true, false) => self.0.extend(screens),
            (false, true) => self.0.clear(),
            _ => {}
        }
    }

    fn hides(&self, stream: &str) -> bool {
        self.0.contains(stream)
    }
}

fn screen_streams(layout: &sdp::Layout) -> Vec<String> {
    sdp::remote_videos(layout).into_iter().filter(|(_, label)| *label == sdp::Label::Screen).map(|(s, _)| s).collect()
}

/// The other side's videos to the sidecar, when they changed: in a group call
/// the ones its media server was asked for, whose each is; otherwise whose they
/// are is the one other person a call with one has.
async fn show_videos(
    voice: &VoiceController,
    layout: &sdp::Layout,
    roster: &BTreeMap<String, String>,
    retired: &Retired,
    group: Option<&Group>,
    shown: &mut Vec<RemoteVideo>,
) {
    let videos: Vec<RemoteVideo> = match group {
        Some(group) => group
            .routing
            .shown(&sdp::video_slots(layout))
            .into_iter()
            .map(|(stream, member, screen)| RemoteVideo { stream, member, screen })
            .collect(),
        None => {
            let member = if roster.len() == 1 { roster.keys().next().cloned() } else { None };
            sdp::remote_videos(layout)
                .into_iter()
                .filter_map(|(stream, label)| {
                    let screen = label == sdp::Label::Screen;
                    if screen && retired.hides(&stream) {
                        return None;
                    }
                    Some(RemoteVideo { stream, member: member.clone()?, screen })
                })
                .collect()
        }
    };
    if videos != *shown {
        *shown = videos.clone();
        voice.remote_videos(videos).await;
    }
}

/// Asks the media server for the videos that started, and stops those that
/// ended, on the call's sections: through the call leg, and on the data channel.
async fn route(
    voice: &VoiceController,
    teams: &TeamsSync,
    chain: &str,
    layout: &sdp::Layout,
    sources: &BTreeMap<String, Vec<Source>>,
    group: &mut Group,
) {
    let slots = sdp::video_slots(layout);
    for (stream, source, screen) in group.routing.plan(&slots, sources) {
        if std::env::var("RV_CALL_DEBUG").as_deref() == Ok("1") {
            eprintln!("teams call: asking for {source:?} on stream {stream}");
        }
        let request = group.channel.request(stream, source, screen);
        let mid = slots.iter().find(|slot| slot.stream_id == stream).map(|slot| slot.mid.as_str());
        let posted = match (&group.apply, mid, &group.control) {
            (Some(link), Some(mid), _) => Some((link, calling::request_video(mid, request.clone()))),
            (_, _, Some(link)) => Some((link, calling::control_video(request.clone()))),
            _ => None,
        };
        if let Some((link, body)) = posted {
            report("video request", teams.service.calling_post(link, chain, &body).await.map(|_| ()));
        }
        voice.send_data(group.channel.sr(request)).await;
    }
}

async fn greet(
    voice: &VoiceController,
    teams: &TeamsSync,
    chain: &str,
    layout: &sdp::Layout,
    sources: &BTreeMap<String, Vec<Source>>,
    links: (Option<String>, Option<String>),
) -> Option<Group> {
    let address = sdp::data_stream(layout)?;
    let mut channel = Channel::new(address);
    voice.send_data(channel.syn()).await;
    let (apply, control) = links;
    let mut group = Group { channel, routing: Routing::default(), apply, control };
    route(voice, teams, chain, layout, sources, &mut group).await;
    Some(group)
}

/// A keep-alive every `every`, the first one `every` from now.
fn keeping(every: Duration) -> tokio::time::Interval {
    let mut keep = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    keep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    keep
}

const ROUTE_CHECK: Duration = Duration::from_secs(2);

pub(super) async fn drive(
    session: &Arc<Session>,
    voice: &VoiceController,
    identity: &mut Identity,
    created: &Value,
    test: bool,
    media: Media,
    pushes: &mut tokio::sync::broadcast::Receiver<Value>,
) {
    let Backend::Teams(teams) = session.backend() else { return };
    let chain = identity.chain.clone();
    let chain = chain.as_str();
    let links = created.get("links").unwrap_or(&Value::Null);
    let notification_links = links.get("notificationLinks").and_then(Value::as_str).map(str::to_owned);
    let conversation = created.get("conversationController").and_then(Value::as_str).unwrap_or("");
    let mut changes = voice.changes();
    let mut offers = voice.local_offers();
    let mut roster: BTreeMap<String, String> = BTreeMap::new();
    let mut taken = calling::Roster::default();
    let mut sources: BTreeMap<String, Vec<Source>> = BTreeMap::new();
    let mut retired = Retired::default();
    let mut group: Option<Group> = None;
    let mut leg_links = calling::LegLinks::default();
    let mut data = voice.data();
    let mut heartbeat = tokio::time::interval(Duration::from_secs(1));
    let mut route_check = tokio::time::interval(ROUTE_CHECK);
    route_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut shown: Vec<RemoteVideo> = Vec::new();
    let mut sharing = false;
    let mut sharing_before: Option<bool> = None;
    let mut acknowledged: Vec<String> = Vec::new();
    let mut keep_every = calling::keep_alive_every(None);
    let mut keep = keeping(keep_every);
    let mut keep_failures = 0u32;
    let mut lobby = false;
    let mut told: Option<Told> = None;
    let Media { mut layout, mut answered, mut renegotiation, mut media_leg } = media;
    let mut answered_at = answered.then(tokio::time::Instant::now);
    let debugging = std::env::var("RV_CALL_DEBUG").as_deref() == Ok("1");
    // Teams' conversation holds this client through this long poll's 30 s lease.
    let broker = links.get("subscribe").and_then(Value::as_str).map(|first| {
        let (session, chain, first) = (session.clone(), chain.to_owned(), first.to_owned());
        tokio::spawn(async move { hold_subscription(session, chain, first).await })
    });
    if let Some(link) = links.get("updateEndpointMetadata").and_then(Value::as_str) {
        report(
            "endpoint metadata",
            teams.service.calling_put(link, chain, &calling::endpoint_metadata(&identity.caller())).await,
        );
    }
    if answered && layout.is_group() {
        group = greet(voice, teams, chain, &layout, &sources, (None, None)).await;
    }
    let ringing = tokio::time::sleep(RINGING);
    tokio::pin!(ringing);
    let leave = loop {
        tokio::select! {
            _ = &mut ringing, if !answered => {
                voice.remote_ended("no_answer").await;
                break true;
            }
            change = changes.recv() => {
                if change.is_err() || voice.snapshot().ended.is_some() {
                    break true;
                }
                if let Some(told) = &mut told {
                    tell(teams, chain, &identity.caller(), &layout, told, voice).await;
                }
            }
            _ = route_check.tick() => {
                let Some(route) = teams.call_route().filter(|route| *route != identity.route) else { continue };
                if debugging {
                    eprintln!("teams call: the socket's route moved: the call's callbacks follow it");
                }
                identity.route = route;
                if let Some(link) = &leg_links.call_leg {
                    let body = calling::register_on_leg(&identity.caller());
                    report("call leg, on the new route", teams.service.calling_post(link, chain, &body).await.map(|_| ()));
                }
                if let Some(link) = &notification_links {
                    let body = calling::notification_links(&identity.caller());
                    report("notification links, on the new route", teams.service.calling_post(link, chain, &body).await.map(|_| ()));
                }
            }
            _ = keep.tick(), if leg_links.call_leg.is_some() => {
                let Some(link) = &leg_links.call_leg else { continue };
                let kept = teams.service.calling_post(link, chain, &calling::keep_alive()).await.map(|_| ());
                if let Some(link) = &notification_links {
                    let body = calling::notification_links(&identity.caller());
                    report("notification links", teams.service.calling_post(link, chain, &body).await.map(|_| ()));
                }
                match kept {
                    Ok(()) => {
                        keep_failures = 0;
                        if keep.period() != keep_every {
                            keep = keeping(keep_every);
                        }
                    }
                    Err(e) => {
                        keep_failures += 1;
                        eprintln!("Teams call: keep-alive: {}", e.message);
                        match calling::keep_alive_retry(keep_failures) {
                            Some(again) => keep = keeping(again.min(keep_every)),
                            None => {
                                keep_failures = 0;
                                keep = keeping(keep_every);
                            }
                        }
                    }
                }
            }
            _ = heartbeat.tick(), if group.is_some() => {
                if let Some(group) = &mut group {
                    voice.send_data(group.channel.heartbeat()).await;
                }
            }
            Ok(frame) = data.recv(), if group.is_some() => {
                for message in datachannel::messages(&frame) {
                    let kind = message.get("type").and_then(Value::as_str).unwrap_or("");
                    if kind == "sr_res" && message.get("result").and_then(Value::as_str) != Some("ok") {
                        eprintln!("Teams call: a video request refused: {message}");
                    } else if debugging && !matches!(kind, "heartbeat" | "bwe") {
                        eprintln!("teams call: data channel {kind}");
                    }
                }
            }
            Ok(()) = offers.changed(), if answered => {
                let Some(made) = offers.borrow_and_update().clone() else { continue };
                let Some(link) = renegotiation.clone().or_else(|| calling::renegotiation_link(created)) else {
                    eprintln!("Teams call: no link to offer anew on");
                    voice.offer_rejected().await;
                    if voice.snapshot().sharing {
                        voice.screen_failed().await;
                    }
                    continue;
                };
                let renewal = if made.fresh {
                    calling::Renewal::Fresh
                } else if made.restart {
                    calling::Renewal::Restart
                } else {
                    calling::Renewal::Change
                };
                if renewal == calling::Renewal::Fresh {
                    layout = if layout.is_group() { sdp::Layout::group() } else { sdp::Layout::default() };
                    group = None;
                    if let Some(told) = &mut told {
                        told.sent = sdp::Sending::default();
                    }
                }
                let sending = sending(voice);
                let offer = sdp::teams_offer(&made.sdp, sending, &mut layout);
                if debugging {
                    eprintln!("teams call: offering ({renewal:?}) {}", sdp::sdp_sections(&offer));
                }
                let modalities = sdp::modalities(&layout, sending);
                let before = std::mem::replace(&mut sharing, sending.screen);
                sharing_before = Some(before);
                let screen = before != sending.screen;
                let mut body =
                    calling::renegotiate(&identity.caller(), &offer, media_leg.as_deref(), &modalities, screen, renewal);
                if renewal == calling::Renewal::Fresh && layout.is_group() {
                    calling::describe_media(&mut body, sdp::media_descriptions(&layout, sdp::Sending::default()));
                }
                let sent = teams.service.calling_post(&link, chain, &body).await.map(|_| ());
                if sent.is_err() {
                    layout.withdraw();
                    voice.offer_rejected().await;
                    sharing_before = None;
                    sharing = before;
                    if screen && sending.screen {
                        voice.screen_failed().await;
                    }
                }
                report("new offer", sent);
            }
            push = pushes.recv() => {
                let envelope = match push {
                    Ok(envelope) => envelope,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break true,
                };
                // The push that follows an answer is not yet known to be 115 rather than 116.
                if answered_at.is_some_and(|at| at.elapsed() > SETTLED)
                    && crate::teams::frames::conversation_over(&envelope)
                        .is_some_and(|over| calling::same_conversation(&over, conversation))
                {
                    voice.remote_ended("remote_ended").await;
                    break false;
                }
                if !calling::is_call_callback(&envelope, &identity.endpoint) {
                    continue;
                }
                let event = calling::call_event(&envelope);
                debug(&envelope, &event);
                match event {
                    CallEvent::Negotiation { sdp, answer_link, media_leg: leg, fresh, escalation } => {
                        if debugging {
                            eprintln!("teams call: new offer{} {}", if fresh { " on a new connection" } else { "" }, sdp::sdp_sections(&sdp));
                        }
                        layout.withdraw();
                        if let Some(before) = sharing_before.take() {
                            sharing = before;
                        }
                        if leg.is_some() {
                            media_leg = leg;
                        }
                        let mut renewed = if fresh && sdp::from_media_server(&sdp) {
                            Some(sdp::Layout::group())
                        } else if fresh {
                            Some(sdp::Layout::default())
                        } else {
                            None
                        };
                        let Some(plain) = sdp::plain_offer(&sdp, renewed.as_mut().unwrap_or(&mut layout)) else {
                            eprintln!("Teams call: a new offer without audio");
                            continue;
                        };
                        let answer = match &renewed {
                            Some(next) => {
                                let channel = next.is_group().then_some(datachannel::LABEL);
                                voice.answer_fresh_offer(&plain, channel).await
                            }
                            None => voice.answer_remote_offer(&plain).await,
                        };
                        let Some(answer) = answer else {
                            eprintln!("Teams call: a new offer went unanswered");
                            continue;
                        };
                        if let Some(next) = renewed.take() {
                            layout = next;
                            group = None;
                        }
                        let sending = sending(voice);
                        let answer = sdp::teams_answer(&answer, &sdp, sending, &layout);
                        if debugging {
                            eprintln!("teams call: answering {}", sdp::sdp_sections(&answer));
                        }
                        let modalities = sdp::modalities(&layout, sending);
                        let body = calling::answer_negotiation(&answer, media_leg.as_deref(), &modalities, fresh, escalation);
                        report("new offer's answer", teams.service.calling_post(&answer_link, chain, &body).await.map(|_| ()));
                        if group.is_none() && layout.is_group() {
                            let links = (leg_links.channel_parameters.clone(), leg_links.video_control.clone());
                            group = greet(voice, teams, chain, &layout, &sources, links).await;
                        } else if let Some(group) = &mut group {
                            route(voice, teams, chain, &layout, &sources, group).await;
                        }
                        show_videos(voice, &layout, &roster, &retired, group.as_ref(), &mut shown).await;
                    }
                    CallEvent::Accepted { sdp, acknowledge, .. } if answered && layout.offering() => {
                        let Some(answer) = sdp::plain_answer(&sdp, &mut layout) else {
                            eprintln!("Teams call: an answer without audio");
                            continue;
                        };
                        voice.remote_answer(&answer).await;
                        sharing_before = None;
                        if let Some(link) = acknowledge {
                            report("answer's acknowledgement", teams.service.calling_post(&link, chain, &json!({})).await.map(|_| ()));
                        }
                        if group.is_none() && layout.is_group() {
                            let links = (leg_links.channel_parameters.clone(), leg_links.video_control.clone());
                            group = greet(voice, teams, chain, &layout, &sources, links).await;
                        } else if let Some(group) = &mut group {
                            route(voice, teams, chain, &layout, &sources, group).await;
                        }
                        if let Some(told) = &mut told {
                            tell(teams, chain, &identity.caller(), &layout, told, voice).await;
                        }
                        show_videos(voice, &layout, &roster, &retired, group.as_ref(), &mut shown).await;
                    }
                    CallEvent::Accepted {
                        sdp,
                        acknowledge,
                        call_leg,
                        renegotiation: link,
                        media_descriptions,
                        channel_parameters,
                        video_control,
                        keep_alive_seconds,
                        lobby: waiting,
                    } if !answered => {
                        let Some(answer) = sdp::plain_answer(&sdp, &mut layout) else {
                            voice.remote_ended("connect_failed").await;
                            break true;
                        };
                        answered = true;
                        answered_at = Some(tokio::time::Instant::now());
                        lobby = waiting;
                        if lobby {
                            eprintln!("Teams call: waiting in the meeting's lobby");
                        }
                        renegotiation = link;
                        leg_links.channel_parameters = channel_parameters.clone();
                        leg_links.video_control = video_control;
                        voice.remote_answer(&answer).await;
                        if layout.is_group() {
                            let links = (leg_links.channel_parameters.clone(), leg_links.video_control.clone());
                            group = greet(voice, teams, chain, &layout, &sources, links).await;
                        }
                        if let Some(link) = acknowledge {
                            let body = calling::acknowledge_acceptance(&identity.caller());
                            let answer = teams.service.calling_post(&link, chain, &body).await;
                            if renegotiation.is_none() {
                                renegotiation = answer.as_ref().ok().and_then(calling::renegotiation_link);
                            }
                            report("acknowledgement", answer.map(|_| ()));
                            acknowledged.push(link);
                        }
                        if debugging && renegotiation.is_none() {
                            eprintln!("teams call: no renegotiation link");
                        }
                        if layout.is_group() && let Some(link) = media_descriptions {
                            let sharer = links.get("updateParticipantProperties").and_then(Value::as_str);
                            let mut started = Told::new(link, channel_parameters, sharer.map(str::to_owned));
                            tell(teams, chain, &identity.caller(), &layout, &mut started, voice).await;
                            told = Some(started);
                        }
                        show_videos(voice, &layout, &roster, &retired, group.as_ref(), &mut shown).await;
                        keep_every = calling::keep_alive_every(keep_alive_seconds);
                        keep = keeping(keep_every);
                        if let Some(link) = call_leg {
                            let body = calling::register_on_leg(&identity.caller());
                            report("call leg", teams.service.calling_post(&link, chain, &body).await.map(|_| ()));
                            keep_failures = 0;
                            leg_links.call_leg = Some(link);
                        }
                        if test && let Some(add) = links.get("addParticipant").and_then(Value::as_str) {
                            let body = calling::invite_test_bot(&identity.caller(), &calling::random_id());
                            let _ = teams.service.calling_post(add, chain, &body).await;
                        }
                    }
                    // A placed call's `callAcceptance` after its `mediaAnswer`, which
                    // took the answer already, or the meeting's after its lobby: its
                    // links are still the call's.
                    CallEvent::Accepted {
                        acknowledge,
                        call_leg,
                        renegotiation: link,
                        media_descriptions,
                        channel_parameters,
                        video_control,
                        keep_alive_seconds,
                        lobby: waiting,
                        ..
                    } => {
                        if lobby && !waiting {
                            eprintln!("Teams call: let in from the meeting's lobby");
                        }
                        lobby = waiting;
                        if channel_parameters.is_some() {
                            leg_links.channel_parameters = channel_parameters.clone();
                        }
                        if video_control.is_some() {
                            leg_links.video_control = video_control;
                        }
                        if let Some(group) = &mut group {
                            group.apply = leg_links.channel_parameters.clone();
                            group.control = leg_links.video_control.clone();
                        }
                        if keep_alive_seconds.is_some() {
                            keep_every = calling::keep_alive_every(keep_alive_seconds);
                            keep = keeping(keep_every);
                        }
                        if let Some(current) = &mut told {
                            if let Some(link) = media_descriptions {
                                current.descriptions = link;
                            }
                            if channel_parameters.is_some() {
                                current.capabilities = channel_parameters;
                            }
                        } else if layout.is_group() && let Some(link) = media_descriptions {
                            let sharer = links.get("updateParticipantProperties").and_then(Value::as_str);
                            let mut started = Told::new(link, channel_parameters, sharer.map(str::to_owned));
                            tell(teams, chain, &identity.caller(), &layout, &mut started, voice).await;
                            told = Some(started);
                        }
                        if let Some(link) = acknowledge.filter(|link| !acknowledged.contains(link)) {
                            let body = calling::acknowledge_acceptance(&identity.caller());
                            let answer = teams.service.calling_post(&link, chain, &body).await;
                            if renegotiation.is_none() {
                                renegotiation = answer.as_ref().ok().and_then(calling::renegotiation_link);
                            }
                            report("acceptance's acknowledgement", answer.map(|_| ()));
                            acknowledged.push(link);
                        }
                        if link.is_some() {
                            renegotiation = link;
                        }
                        if let Some(link) = call_leg.filter(|link| leg_links.call_leg.as_ref() != Some(link)) {
                            let body = calling::register_on_leg(&identity.caller());
                            report("call leg", teams.service.calling_post(&link, chain, &body).await.map(|_| ()));
                            keep_failures = 0;
                            leg_links.call_leg = Some(link);
                        }
                    }
                    CallEvent::Relinked(moved) => {
                        if let Some(link) = moved.call_leg.filter(|link| leg_links.call_leg.as_ref() != Some(link)) {
                            let body = calling::register_on_leg(&identity.caller());
                            report("call leg, moved", teams.service.calling_post(&link, chain, &body).await.map(|_| ()));
                            keep_failures = 0;
                            leg_links.call_leg = Some(link);
                        }
                        if moved.renegotiation.is_some() {
                            renegotiation = moved.renegotiation;
                        }
                        if moved.channel_parameters.is_some() {
                            leg_links.channel_parameters = moved.channel_parameters;
                        }
                        if moved.video_control.is_some() {
                            leg_links.video_control = moved.video_control;
                        }
                        if let Some(told) = &mut told {
                            if let Some(link) = moved.media_descriptions {
                                told.descriptions = link;
                            }
                            if leg_links.channel_parameters.is_some() {
                                told.capabilities = leg_links.channel_parameters.clone();
                            }
                        }
                        if let Some(group) = &mut group {
                            group.apply = leg_links.channel_parameters.clone();
                            group.control = leg_links.video_control.clone();
                        }
                    }
                    CallEvent::Retargeted { ok } => {
                        if debugging || !ok {
                            eprintln!("teams call: moved to the new connection: {}", if ok { "done" } else { "refused" });
                        }
                    }
                    CallEvent::Rejected { reason } => {
                        eprintln!("Teams call: an offer refused: {reason}");
                        if layout.offering() {
                            layout.withdraw();
                            voice.offer_rejected().await;
                        }
                        if let Some(before) = sharing_before.take() {
                            if sharing && !before {
                                voice.screen_failed().await;
                            }
                            sharing = before;
                        }
                    }
                    CallEvent::Other => {}
                    CallEvent::Roster(update) => {
                        let Some((changed, members)) = taken.take(update) else {
                            if debugging {
                                eprintln!("teams call: a stale roster dropped");
                            }
                            continue;
                        };
                        if let Some(named) = members {
                            roster.retain(|mri, _| named.contains(&mri.to_ascii_lowercase()));
                            sources.retain(|mri, _| named.contains(&mri.to_ascii_lowercase()));
                        }
                        for change in changed {
                            if change.mri.eq_ignore_ascii_case(&identity.mri) {
                                continue;
                            }
                            if change.present {
                                let before = sources.get(&change.mri).map(Vec::as_slice).unwrap_or_default();
                                retired.roster(before, &change.sources, screen_streams(&layout));
                                sources.insert(change.mri.clone(), change.sources);
                                roster.insert(change.mri, change.name);
                            } else {
                                sources.remove(&change.mri);
                                roster.remove(&change.mri);
                            }
                        }
                        if let Some(group) = &mut group {
                            route(voice, teams, chain, &layout, &sources, group).await;
                        }
                        let members = roster
                            .iter()
                            .map(|(id, name)| RemoteMember { id: id.clone(), name: name.clone(), muted: false })
                            .collect();
                        voice.remote_roster(members).await;
                        show_videos(voice, &layout, &roster, &retired, group.as_ref(), &mut shown).await;
                    }
                    CallEvent::Ended { .. } => {
                        voice.remote_ended("remote_ended").await;
                        break false;
                    }
                }
            }
        }
    };
    if let Some(broker) = broker {
        broker.abort();
    }
    if leave && let Some(link) = links.get("leave").and_then(Value::as_str) {
        let _ = teams.service.calling_post(link, chain, &calling::leave_call(&identity.caller())).await;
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
}
