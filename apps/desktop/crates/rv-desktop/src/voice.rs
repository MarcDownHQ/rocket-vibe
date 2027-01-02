//! What a voice session shows and plays, whatever draws it: its people, its
//! cues, its rings, the arrangement of its tiles, and this machine's voice
//! choices (`rv_core::voice_prefs`, which the SwiftUI app reads too).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use rv_core::native::NativeSession;
use rv_core::native::crypto::enrollment::rooms;
use rv_core::native::security::Guard;
use rv_core::voice::{
    ConnectionState, Device, Ended, LOCAL_PREVIEW, ScreenKind, ScreenQuality, Share, Snapshot, VideoSource, VoiceKeys,
};
use rv_core::voice_prefs::VoicePrefs;
use rv_protocol::voice::{RingState, VoiceRing};

use crate::i18n::{call_duration, t, tf};
use crate::runtime;
use crate::sounds::Sound;

/// Someone in a room's voice session, as a row or a card shows them.
#[derive(Debug, Clone, PartialEq)]
pub struct Occupant {
    pub uid: String,
    pub name: String,
    pub muted: bool,
    pub deafened: bool,
    pub local: bool,
    pub camera: bool,
    pub screen: bool,
    /// Muted for this side only (its listening choices).
    pub muted_here: bool,
}

impl Occupant {
    /// What their shared screen says until its first picture: nothing for this side's own.
    pub fn screen_waiting(&self) -> Option<String> {
        (!self.local).then(|| tf("voice_session.screen_waiting", &[("name", &self.name)]))
    }
}

fn display(display_name: &str, username: &str) -> String {
    if display_name.is_empty() { username } else { display_name }.to_owned()
}

/// Who is in the room's session: this device's own view when it is in it, else the server's.
pub fn occupants(session: &NativeSession, rid: &str, snapshot: &Snapshot) -> Vec<Occupant> {
    let live = session.voice_participants(rid);
    let me = &session.info.user_id;
    let listening = session.voice().listening();
    let muted_here = |uid: &str| listening.people.get(uid).is_some_and(|p| p.muted);
    if snapshot.room.as_deref() == Some(rid) && !snapshot.participants.is_empty() {
        return snapshot
            .participants
            .iter()
            .map(|p| {
                let name = live
                    .iter()
                    .find(|o| o.user.id == p.identity)
                    .map(|o| display(&o.user.display_name, &o.user.username))
                    .or_else(|| {
                        session
                            .store
                            .profile_identity(&p.identity)
                            .ok()
                            .flatten()
                            .map(|s| display(&s.user.display_name, &s.user.username))
                    })
                    .unwrap_or_else(|| if p.local { session.info.username.clone() } else { String::new() });
                Occupant {
                    uid: p.identity.clone(),
                    name,
                    muted: p.muted,
                    deafened: p.deafened,
                    local: p.local || &p.identity == me,
                    camera: p.camera,
                    screen: p.screen,
                    muted_here: muted_here(&p.identity),
                }
            })
            .collect();
    }
    live.into_iter()
        .map(|o| Occupant {
            name: display(&o.user.display_name, &o.user.username),
            local: &o.user.id == me,
            muted_here: muted_here(&o.user.id),
            uid: o.user.id,
            muted: o.muted,
            deafened: o.deafened,
            camera: o.camera,
            screen: o.screen,
        })
        .collect()
}

/// Someone's camera or screen in the frames of the session that shows them:
/// this side's previews go under their own identity whatever the provider calls it.
pub fn video_identity(o: &Occupant) -> String {
    if o.local { LOCAL_PREVIEW.to_owned() } else { o.uid.clone() }
}

pub fn shared_screen_present(snapshot: &Snapshot, identity: &str) -> bool {
    snapshot.ended.is_none()
        && snapshot.participants.iter().find(|p| p.screen && !p.local).is_some_and(|p| p.identity == identity)
}

/// Whether someone's camera or screen is still there to be shown.
pub fn track_present(snapshot: &Snapshot, identity: &str, source: VideoSource) -> bool {
    snapshot.ended.is_none()
        && snapshot.participants.iter().any(|p| {
            (p.identity == identity || (p.local && identity == LOCAL_PREVIEW))
                && match source {
                    VideoSource::Camera => p.camera,
                    VideoSource::Screen => p.screen,
                }
        })
}

/// What a snapshot shows apart from who speaks: a change here rebuilds, the
/// rest (about ten times a second) only lights avatars.
pub type Shape = (Option<String>, ConnectionState, [bool; 4], Share, Vec<(String, [bool; 4])>);
pub fn shape(s: &Snapshot) -> Shape {
    (
        s.room.clone(),
        s.state,
        [s.can_publish, s.microphone, s.deafened, s.camera],
        s.share(),
        s.participants.iter().map(|p| (p.identity.clone(), [p.muted, p.deafened, p.camera, p.screen])).collect(),
    )
}

/// The sounds and messages (their translation keys) of a change in the session.
#[derive(Debug, Default, PartialEq)]
pub struct Cues {
    pub sounds: Vec<Sound>,
    pub toasts: Vec<&'static str>,
}

pub fn cues(before: &Snapshot, now: &Snapshot) -> Cues {
    let mut cues = Cues::default();
    let connected = |s: &Snapshot| s.state == ConnectionState::Connected;
    if connected(now) && (!connected(before) || before.room != now.room) {
        cues.sounds.push(Sound::Join);
    } else if connected(now) && connected(before) && !now.deafened {
        let others =
            |s: &Snapshot| s.participants.iter().filter(|p| !p.local).map(|p| p.identity.clone()).collect::<Vec<_>>();
        let (was, is) = (others(before), others(now));
        if is.iter().any(|p| !was.contains(p)) {
            cues.sounds.push(Sound::Join);
        } else if was.iter().any(|p| !is.contains(p)) {
            cues.sounds.push(Sound::Leave);
        }
    }
    if now.room.is_some() && before.room == now.room {
        if before.microphone != now.microphone {
            cues.sounds.push(if now.microphone { Sound::Unmute } else { Sound::Mute });
        } else if before.deafened != now.deafened {
            cues.sounds.push(if now.deafened { Sound::Mute } else { Sound::Unmute });
        }
    }
    if connected(now) && before.room == now.room && now.muted_speech > before.muted_speech {
        cues.toasts.push("voice_session.muted_speech");
    }
    // A device or capture the sidecar could not open or keep; a closed picker says nothing.
    if now.error != before.error
        && let Some(key) = match now.error.as_deref() {
            Some("camera_unavailable") => Some("voice_session.camera_unavailable"),
            Some("speakers_unavailable") => Some("voice_session.speakers_unavailable"),
            Some("microphone_unavailable") => Some("voice_session.microphone_unavailable"),
            _ => now.share_refusal(),
        }
    {
        cues.toasts.push(key);
    }
    if now.ended != before.ended
        && let Some(ended) = &now.ended
    {
        match ended {
            Ended::Left => cues.sounds.push(Sound::Leave),
            Ended::MovedElsewhere => cues.toasts.push("voice_session.moved"),
            Ended::Removed(_) => {
                cues.sounds.push(Sound::Leave);
                cues.toasts.push("voice_session.removed");
            }
            // A sidecar that never started is told by the join's own failure.
            Ended::Failed(code) if code.starts_with("voice_") => {}
            Ended::Failed(_) => cues.toasts.push("voice_session.lost"),
        }
    }
    cues
}

/// A call of another member, ringing here.
#[derive(Debug, Clone, PartialEq)]
pub struct IncomingRing {
    pub id: String,
    pub room: String,
    pub caller: String,
}

/// What a session's rings ask for now.
#[derive(Debug, Default, PartialEq)]
pub struct RingsNow {
    pub incoming: Option<IncomingRing>,
    /// This side calls, and is in the room it rings.
    pub outgoing: bool,
    /// A ring just ended without an answer.
    pub missed: bool,
    /// The missed one was this side's, still in the call: alone, it hangs up.
    pub unanswered: bool,
}

/// A session's rings as last seen, to tell the ones that just ended.
#[derive(Debug, Default)]
pub struct Rings {
    seen: HashMap<String, RingState>,
    /// The ring last answered, declined or ignored here, until the server resolves it.
    answered: Option<String>,
}

impl Rings {
    pub fn answer(&mut self, id: &str) {
        self.answered = Some(id.to_owned());
    }

    pub fn look(&mut self, rings: &[VoiceRing], me: &str, snapshot: &Snapshot) -> RingsNow {
        let mut now = RingsNow::default();
        let here = |ring: &VoiceRing| snapshot.room.as_deref() == Some(&ring.room_id);
        for ring in rings {
            let mine = ring.caller.id == me;
            let before = self.seen.insert(ring.id.clone(), ring.state);
            if before == Some(RingState::Ringing)
                && (ring.state == RingState::Missed || (ring.state == RingState::Declined && mine))
            {
                now.missed = true;
                now.unanswered |= mine && here(ring);
            }
        }
        self.seen.retain(|id, _| rings.iter().any(|r| &r.id == id));
        let mut ringing = rings.iter().filter(|r| r.state == RingState::Ringing);
        now.outgoing = ringing.clone().any(|r| r.caller.id == me && here(r));
        now.incoming = ringing
            .find(|r| r.callee.id == me && self.answered.as_deref() != Some(r.id.as_str()) && !here(r))
            .map(|r| IncomingRing {
                id: r.id.clone(),
                room: r.room_id.clone(),
                caller: display(&r.caller.display_name, &r.caller.username),
            });
        now
    }
}

impl RingsNow {
    /// What plays over and over. `quiet`: the prompt shows without a sound, as
    /// the server rings no device. A `direct` call rings back, then ends with
    /// the other person: no hold music there.
    pub fn tone(&self, snapshot: &Snapshot, direct: bool, quiet: bool) -> Option<Sound> {
        if self.incoming.is_some() {
            (!quiet).then_some(Sound::Ringtone)
        } else if self.outgoing {
            Some(Sound::Ringback)
        } else {
            snapshot.hold_music(direct || self.unanswered, hold_music()).then_some(Sound::HoldMusic)
        }
    }
}

/// Whether a call rings in this room.
pub fn rings_in(rings: &[VoiceRing], rid: &str) -> bool {
    rings.iter().any(|r| r.room_id == rid && r.state == RingState::Ringing)
}

/// What to say of a refused call or share.
pub fn refusal(code: &str) -> &'static str {
    match code {
        "voice_encrypted_room" => "voice_session.encrypted",
        "voice_key_unavailable" => "voice_session.key_unavailable",
        "voice_unavailable" | "unsupported_feature" => "voice_session.unavailable",
        "screen_taken" => "voice_session.screen_taken",
        "screen_unavailable" | "voice_not_connected" => "voice_session.screen_unavailable",
        _ => "voice_session.join_failed",
    }
}

/// An encrypted room's voice keys, from this installation's crypto vault: the
/// room's access opens at the first ask and stays while the session asks again.
/// rv-core asks only in an encrypted room.
pub fn voice_keys(session: &Arc<NativeSession>, room: &str) -> VoiceKeys {
    let (session, room) = (Arc::downgrade(session), room.to_owned());
    let path = glib::user_data_dir().join("rocket-vibe-rs/native-crypto");
    let cached: Arc<tokio::sync::Mutex<Option<rooms::Access>>> = Arc::default();
    Arc::new(move || {
        let (session, room, path, cached) = (session.clone(), room.clone(), path.clone(), cached.clone());
        Box::pin(async move {
            let mut cached = cached.lock().await;
            if cached.is_none() {
                let session = session.upgrade()?;
                let settings = session
                    .crypto_settings(Guard::new(), path, Arc::new(rv_crypto::protected::system::Keyring))
                    .await
                    .ok()?;
                *cached = Some(settings.room(room).await.ok()?);
            }
            match cached.as_ref()?.voice_key().await {
                Ok(key) => key,
                // A closed access opens again at the next ask.
                Err(_) => {
                    if let Some(access) = cached.take() {
                        access.close();
                    }
                    None
                }
            }
        })
    })
}

/// The people of a call whose provider is not Vibez, named by `name` when it sends only ids.
pub fn call_people(snapshot: &Snapshot, name: impl Fn(&str) -> Option<String>) -> Vec<Occupant> {
    snapshot
        .participants
        .iter()
        .map(|p| Occupant {
            uid: p.identity.clone(),
            name: if p.local {
                t("call.you").to_owned()
            } else {
                p.name.clone().or_else(|| name(&p.identity)).unwrap_or_else(|| p.identity.clone())
            },
            muted: p.muted,
            deafened: p.deafened,
            local: p.local,
            camera: p.camera,
            screen: p.screen,
            muted_here: false,
        })
        .collect()
}

/// The line a call shows about this side's share, apart from the button that starts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareStrip {
    pub text: String,
    /// Shared now, or starting: its button stops it. Otherwise it says why it
    /// stopped, until its button is pressed.
    pub live: bool,
}

impl ShareStrip {
    pub fn of(snapshot: &Snapshot) -> Option<Self> {
        let live = snapshot.share_label().map(|text| ShareStrip { text, live: true });
        live.or_else(|| snapshot.share_notice().map(|text| ShareStrip { text, live: false }))
    }

    pub fn button(&self) -> &'static str {
        t(if self.live { "voice_session.stop_screen" } else { "voice_share.understood" })
    }
}

/// A call's state in words: its length once someone else is there.
pub fn call_status(snapshot: &Snapshot, connected_at: Option<Instant>) -> String {
    if let Some(label) = snapshot.transfer_label().or_else(|| snapshot.hold_label()) {
        return label;
    }
    if snapshot.state != ConnectionState::Reconnecting
        && let Some(label) = snapshot.progress_label()
    {
        return label.to_owned();
    }
    match (snapshot.state, connected_at) {
        (ConnectionState::Reconnecting, _) => t("voice_session.reconnecting").to_owned(),
        (ConnectionState::Connected, Some(_)) if snapshot.participants.iter().all(|p| p.local) => {
            t("call.waiting").to_owned()
        }
        (ConnectionState::Connected, Some(at)) => call_duration(at.elapsed().as_secs()),
        _ => t("call.connecting").to_owned(),
    }
}

/// Why the call ended, in words.
pub fn end_reason(ended: &Ended) -> String {
    match ended.explained() {
        (key, Some(reason)) => tf(key, &[("reason", reason)]),
        (key, None) => t(key).to_owned(),
    }
}

/// Between the tiles of a call.
pub const TILE_GAP: i32 = 12;

/// Columns, then a tile's width and height, for `count` tiles in `width` by
/// `height`: the column count whose 16:9 tiles come out largest.
pub fn arrange(count: usize, width: i32, height: i32) -> (usize, i32, i32) {
    let mut best = (1, 0, 0);
    for columns in 1..=count.max(1) {
        let rows = count.max(1).div_ceil(columns) as i32;
        let cell_w = (width - TILE_GAP * (columns as i32 - 1)) / columns as i32;
        let cell_h = (height - TILE_GAP * (rows - 1)) / rows;
        let w = cell_w.min(cell_h * 16 / 9).max(0);
        if w > best.1 {
            best = (columns, w, w * 9 / 16);
        }
    }
    best
}

/// The voice choices in the config dir.
pub fn prefs() -> VoicePrefs {
    VoicePrefs::new(crate::config_dir())
}

/// Keeps a session's listening choices for the next run.
pub fn save_listening(session: &NativeSession) {
    prefs().save_listening(session.voice());
}

/// Whether the hold music plays while alone in a call.
pub fn hold_music() -> bool {
    prefs().hold_music()
}

pub fn minimize_choice(teams: bool, source: Option<ScreenKind>) -> Option<bool> {
    match (teams, source) {
        (true, Some(ScreenKind::Screen)) => Some(true),
        (true, None) => Some(false),
        _ => None,
    }
}

#[derive(Default)]
pub struct ShareWindow(std::cell::Cell<bool>);

impl ShareWindow {
    pub fn starting(&self, minimized: bool) {
        self.0.set(minimized);
    }

    pub fn restore(&self, snapshot: &Snapshot) -> bool {
        if snapshot.ended.is_some() || snapshot.sharing_live() {
            self.0.set(false);
        }
        !snapshot.sharing && self.0.replace(false)
    }
}

pub fn share_quality() -> ScreenQuality {
    prefs().share_quality()
}

pub fn save_share_quality(quality: ScreenQuality) {
    prefs().set_share_quality(quality);
}

/// Hands the saved choices to a session's controller: its next connections
/// use them.
pub fn apply(session: &Arc<NativeSession>) {
    let session = session.clone();
    // The share-call choice and the listening ones apply at once, the devices
    // as the controller takes them.
    session.voice().set_share_call(prefs().share_call());
    if let Some(listening) = prefs().listening() {
        session.voice().restore_listening(listening);
    }
    runtime().spawn(async move { prefs().apply(session.voice()).await });
}

/// Device names as shown: the system default first, then each device, two
/// devices of the same name told apart by a number.
pub fn device_labels(devices: &[Device]) -> Vec<String> {
    let mut labels = vec![t("voice_settings.default").to_owned()];
    for (index, device) in devices.iter().enumerate() {
        let before = devices[..index].iter().filter(|d| d.name == device.name).count();
        labels.push(if before == 0 { device.name.clone() } else { format!("{} ({})", device.name, before + 1) });
    }
    labels
}

/// A device's position in `device_labels`; a saved device missing now (unplugged)
/// shows the default without forgetting the choice.
pub fn chosen_device(session: &NativeSession, devices: &[Device], input: bool) -> usize {
    let (selected_input, selected_output) = session.voice().selected_devices();
    let chosen =
        if input { selected_input } else { selected_output }.or_else(|| prefs().device(input)).unwrap_or_default();
    devices.iter().position(|d| d.id == chosen).map_or(0, |i| i + 1)
}

/// The device at `position` of `device_labels` chosen: saved, and handed to the controller.
pub fn choose_device(session: &Arc<NativeSession>, devices: &[Device], input: bool, position: usize) {
    let id = match position {
        0 => String::new(),
        n => match devices.get(n - 1) {
            Some(device) => device.id.clone(),
            None => return,
        },
    };
    prefs().set_device(input, &id);
    let session = session.clone();
    runtime().spawn(async move {
        if input {
            session.voice().select_input(&id).await;
        } else {
            session.voice().select_output(&id).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use rv_core::voice::Participant;
    use rv_protocol::User;

    use super::*;

    fn person(identity: &str, local: bool) -> Participant {
        Participant {
            identity: identity.into(),
            local,
            muted: false,
            deafened: false,
            speaking: false,
            level: 0.0,
            camera: false,
            screen: false,
            name: None,
        }
    }

    fn connected(people: &[(&str, bool)]) -> Snapshot {
        Snapshot {
            room: Some("r".into()),
            state: ConnectionState::Connected,
            microphone: true,
            participants: people.iter().map(|(id, local)| person(id, *local)).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn only_a_connected_pair_with_a_hold_action_shows_hold() {
        use rv_core::voice::{CallHold, HoldAction, HoldPhase};
        let mut call = connected(&[("me", true), ("bob", false)]);
        assert_eq!(call.hold_button(HoldAction::Hold), None);
        call.call_hold = Some(CallHold { phase: HoldPhase::Live, since: None, share_ended: false, can_hold: true });
        assert_eq!(call.hold_button(HoldAction::Hold), Some(t("call.hold")));
        assert_eq!(call.hold_label(), None);
        call.state = ConnectionState::Reconnecting;
        assert_eq!(call.hold_button(HoldAction::Hold), None);
        assert_eq!(call_status(&call, None), t("voice_session.reconnecting"));
    }

    #[test]
    fn hold_actions_and_recovery_follow_the_confirmed_state() {
        use rv_core::voice::{CallHold, HoldAction, HoldPhase};
        let mut call = connected(&[("me", true), ("bob", false)]);
        call.room = Some("Bob".into());
        call.local_hold = true;
        call.call_video = Some((true, true));
        let buttons = |s: &Snapshot| [HoldAction::Hold, HoldAction::Resume, HoldAction::Back].map(|a| s.hold_button(a));
        let state = |phase, can_hold| Some(CallHold { phase, can_hold, since: None, share_ended: false });
        call.call_hold = state(HoldPhase::Holding, false);
        assert_eq!(call_status(&call, None), t("call.holding"));
        assert_eq!(buttons(&call), [None, Some(t("call.resume")), None]);
        assert_eq!(call.call_controls(), (false, false));
        call.call_hold = state(HoldPhase::HoldFailed, true);
        let back = Some(t("call.hold_back"));
        let retry = Some(t("call.hold_retry"));
        assert_eq!(call_status(&call, None), tf("call.hold_failed", &[("name", "Bob")]));
        assert_eq!(buttons(&call), [retry, None, back]);
        call.call_hold = state(HoldPhase::HoldFailed, false);
        assert_eq!(buttons(&call), [None, None, back]);
        call.call_hold = state(HoldPhase::Held, false);
        call.call_hold.as_mut().unwrap().since = Some(Instant::now() - std::time::Duration::from_secs(65));
        assert!(call_status(&call, None).contains("1:0"));
        assert_eq!(buttons(&call), [None, Some(t("call.resume")), None]);
        call.call_hold = state(HoldPhase::Resuming, false);
        assert_eq!(call_status(&call, None), t("call.resuming"));
        assert_eq!(buttons(&call), [None; 3]);
        call.call_hold = state(HoldPhase::ResumeFailed, false);
        call.state = ConnectionState::Reconnecting;
        assert_eq!(call_status(&call, None), t("call.resume_failed"));
        assert_eq!(buttons(&call), [None, retry, None]);
        call.call_hold = state(HoldPhase::Replaced, false);
        assert_eq!(call_status(&call, None), t("call.hold_replaced"));
        assert_eq!(buttons(&call), [None, None, back]);
        call.ended = Some(Ended::Left);
        assert_eq!(buttons(&call), [None; 3]);
        assert_eq!(call.hold_label(), None);
    }

    #[test]
    fn someone_elses_screen_says_it_is_awaited_and_ones_own_does_not() {
        let mut who = Occupant {
            uid: "u".into(),
            name: "Bob".into(),
            muted: false,
            deafened: false,
            local: false,
            camera: false,
            screen: true,
            muted_here: false,
        };
        assert!(who.screen_waiting().unwrap().contains("Bob"));
        who.local = true;
        assert_eq!(who.screen_waiting(), None);
    }

    #[test]
    fn a_share_is_said_with_the_way_to_stop_it_then_why_it_stopped() {
        let mut call = connected(&[("me", true)]);
        assert_eq!(ShareStrip::of(&call), None);
        call.sharing = true;
        let starting = ShareStrip::of(&call).unwrap();
        assert_eq!((starting.live, starting.text.as_str()), (true, t("voice_share.starting")));
        assert_eq!(starting.button(), t("voice_session.stop_screen"));
        call.share_accepted = true;
        call.participants[0].screen = true;
        assert_eq!(ShareStrip::of(&call).unwrap().text, t("voice_share.on"));
        call.sharing = false;
        call.error = Some("screen_held".into());
        let ended = ShareStrip::of(&call).unwrap();
        assert_eq!((ended.live, ended.text.as_str()), (false, t("voice_share.held")));
        assert_eq!(ended.button(), t("voice_share.understood"));
    }

    fn ring(caller: &str, callee: &str, state: RingState) -> VoiceRing {
        let user = |id: &str| -> User {
            serde_json::from_value(serde_json::json!({ "id": id, "username": id, "display_name": "" })).unwrap()
        };
        VoiceRing {
            id: "ring".into(),
            room_id: "r".into(),
            caller: user(caller),
            callee: user(callee),
            state,
            expires_in_ms: 1000,
        }
    }

    #[test]
    fn a_change_plays_its_cue() {
        let (alone, both) = (connected(&[("me", true)]), connected(&[("me", true), ("peer", false)]));
        assert_eq!(cues(&Snapshot::default(), &alone).sounds, [Sound::Join]);
        assert_eq!(cues(&alone, &both).sounds, [Sound::Join]);
        assert_eq!(cues(&both, &alone).sounds, [Sound::Leave]);
        let muted = Snapshot { microphone: false, ..both.clone() };
        assert_eq!(cues(&both, &muted).sounds, [Sound::Mute]);
        let lost = Snapshot { ended: Some(Ended::Failed("sidecar_exited".into())), ..Default::default() };
        assert_eq!(cues(&both, &lost), Cues { sounds: vec![], toasts: vec!["voice_session.lost"] });
        assert_eq!(cues(&both, &both), Cues::default());
    }

    #[test]
    fn a_ring_is_prompted_until_answered_and_missed_once() {
        let (idle, mut rings) = (Snapshot::default(), Rings::default());
        let now = rings.look(&[ring("peer", "me", RingState::Ringing)], "me", &idle);
        assert_eq!(now.incoming.as_ref().map(|r| r.caller.as_str()), Some("peer"));
        assert_eq!(now.tone(&idle, false, false), Some(Sound::Ringtone));
        assert_eq!(now.tone(&idle, false, true), None);
        rings.answer("ring");
        assert!(rings.look(&[ring("peer", "me", RingState::Ringing)], "me", &idle).incoming.is_none());
        assert!(rings.look(&[ring("peer", "me", RingState::Missed)], "me", &idle).missed);
        assert_eq!(rings.look(&[ring("peer", "me", RingState::Missed)], "me", &idle), RingsNow::default());
    }

    #[test]
    fn a_call_nobody_answers_is_told_to_its_caller() {
        let (alone, mut rings) = (connected(&[("me", true)]), Rings::default());
        let now = rings.look(&[ring("me", "peer", RingState::Ringing)], "me", &alone);
        assert!(now.outgoing && now.incoming.is_none());
        assert_eq!(now.tone(&alone, true, false), Some(Sound::Ringback));
        let now = rings.look(&[ring("me", "peer", RingState::Declined)], "me", &alone);
        assert!(now.missed && now.unanswered);
        assert_eq!(now.tone(&alone, false, false), None);
    }

    #[test]
    fn separate_window_tracks_only_the_original_remote_presentation() {
        let mut call = connected(&[("me", true), ("other", false), ("peer", false)]);
        call.participants[0].screen = true;
        call.participants[2].camera = true;
        assert!(!shared_screen_present(&call, "me"));
        assert!(!shared_screen_present(&call, LOCAL_PREVIEW));
        assert!(!shared_screen_present(&call, "peer"));
        call.participants[2].screen = true;
        assert!(shared_screen_present(&call, "peer"));
        call.participants[1].screen = true;
        assert!(!shared_screen_present(&call, "peer"));
        assert!(shared_screen_present(&call, "other"));
        call.participants[1].screen = false;
        assert!(!shared_screen_present(&call, "other"));
        call.ended = Some(Ended::Left);
        assert!(!shared_screen_present(&call, "peer"));
    }

    #[test]
    fn only_a_known_teams_screen_minimizes_by_default() {
        assert_eq!(minimize_choice(true, Some(ScreenKind::Screen)), Some(true));
        assert_eq!(minimize_choice(true, None), Some(false));
        assert_eq!(minimize_choice(true, Some(ScreenKind::Window)), None);
        for kind in [None, Some(ScreenKind::Screen), Some(ScreenKind::Window)] {
            assert_eq!(minimize_choice(false, kind), None);
        }
    }

    #[test]
    fn cancelling_before_the_share_goes_live_restores_only_the_window_we_minimized() {
        let window = ShareWindow::default();
        let mut call = connected(&[("me", true)]);
        window.starting(false);
        assert!(!window.restore(&call));
        window.starting(true);
        call.sharing = true;
        assert!(!window.restore(&call));
        call.sharing = false;
        assert!(window.restore(&call));
        assert!(!window.restore(&call));

        window.starting(true);
        call.sharing = true;
        call.share_accepted = true;
        call.participants[0].screen = true;
        assert!(!window.restore(&call));
        call.sharing = false;
        assert!(!window.restore(&call));

        window.starting(true);
        call.ended = Some(Ended::Left);
        assert!(!window.restore(&call));
    }

    #[test]
    fn a_video_follows_only_the_selected_track() {
        let mut snapshot = Snapshot {
            participants: vec![Participant { camera: true, ..person("peer", false) }],
            ..Default::default()
        };
        assert!(track_present(&snapshot, "peer", VideoSource::Camera));
        assert!(!track_present(&snapshot, "peer", VideoSource::Screen));
        assert!(!track_present(&snapshot, LOCAL_PREVIEW, VideoSource::Camera));
        snapshot.participants[0].local = true;
        assert!(track_present(&snapshot, LOCAL_PREVIEW, VideoSource::Camera));
        snapshot.participants[0].camera = false;
        snapshot.participants[0].screen = true;
        assert!(!track_present(&snapshot, LOCAL_PREVIEW, VideoSource::Camera));
        assert!(track_present(&snapshot, LOCAL_PREVIEW, VideoSource::Screen));
        snapshot.participants.clear();
        assert!(!track_present(&snapshot, LOCAL_PREVIEW, VideoSource::Screen));
    }

    #[test]
    fn tiles_take_the_largest_arrangement() {
        // One person: the whole width at 16:9.
        assert_eq!(arrange(1, 1600, 900), (1, 1600, 900));
        // Two in a wide room: side by side.
        assert_eq!(arrange(2, 1600, 900).0, 2);
        // Two in a tall room: stacked.
        assert_eq!(arrange(2, 600, 1000).0, 1);
        // Four in a 16:9 room: two by two.
        assert_eq!(arrange(4, 1600, 900).0, 2);
        // Five: three, then two centred.
        assert_eq!(arrange(5, 1600, 900).0, 3);
        assert_eq!(arrange(0, 100, 100).0, 1);
    }

    #[test]
    fn devices_of_one_name_are_told_apart() {
        let device = |id: &str, name: &str| Device { id: id.into(), name: name.into(), default: false };
        let devices = [device("a", "Screen"), device("b", "Screen"), device("c", "Headset")];
        assert_eq!(device_labels(&devices)[1..], ["Screen", "Screen (2)", "Headset"]);
    }
}
