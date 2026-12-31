//! A call carried natively for the SwiftUI app (Rocket.Chat's Jitsi provider,
//! kChat's kMeet, Slack's huddles, WhatsApp's calls), as GTK's `native_call.rs` does: a voice
//! controller of its own and its `rv-voice` sidecar, with cameras and a shared
//! screen where the provider carries them. `start_jitsi_call`
//! and `Chat::start_huddle_call` answer None when the call cannot be joined, and
//! the app then opens its page.
use crate::native_voice::{VoiceFrame, VoiceMember, VoiceSource, frame, sources};
use crate::{RvError, on_tokio};
use rv_core::session::Session;
use rv_core::voice::{ConnectionState, Ended, LOCAL_PREVIEW, ScreenQuality, VideoSource, VoiceController, thumbnail};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

#[derive(uniffi::Object)]
pub struct JitsiCallSession {
    voice: VoiceController,
    /// The account of a call whose provider sends only ids (a Slack huddle), which names them.
    naming: Option<Arc<Session>>,
    /// A Mattermost call's id, whose people are named by its session ids.
    plugin_call: Option<String>,
    asked: Mutex<HashSet<String>>,
}

/// Places a native Teams call in this chat, or joins the one running there
/// (`join`, or any call of a channel or a meeting); None when it cannot be
/// carried natively.
pub(crate) async fn start_teams(
    session: Arc<Session>,
    rid: String,
    title: String,
    join: bool,
) -> Option<Arc<JitsiCallSession>> {
    if !rv_core::voice::available() || !session.teams_call_possible(&rid) {
        return None;
    }
    on_tokio(async move {
        let voice = VoiceController::new();
        let target = if join { rv_core::teams_call::Target::Join(rid) } else { rv_core::teams_call::Target::Room(rid) };
        session.place_teams_call(&voice, target, &title).await.ok()?;
        Some(Arc::new(JitsiCallSession { voice, naming: None, plugin_call: None, asked: Mutex::default() }))
    })
    .await
}

/// Joins a Mattermost channel's call (the Calls plugin), starting it when none
/// runs; None when it cannot be joined, which has no page to fall back to.
pub(crate) async fn start_plugin_call(
    session: Arc<Session>,
    call_id: String,
    title: String,
) -> Option<Arc<JitsiCallSession>> {
    if !rv_core::voice::available() {
        return None;
    }
    on_tokio(async move {
        let call = session.join_mattermost_call(&call_id).await.ok()?;
        let voice = VoiceController::new();
        voice.connect_mattermost(&title, &call).await.ok()?;
        Some(Arc::new(JitsiCallSession {
            voice,
            naming: Some(session),
            plugin_call: Some(call_id),
            asked: Mutex::default(),
        }))
    })
    .await
}

/// Answers the Teams call ringing in `rid` natively; None when it cannot be.
pub(crate) async fn answer_teams(session: Arc<Session>, rid: String, title: String) -> Option<Arc<JitsiCallSession>> {
    if !rv_core::voice::available() || !session.teams_call_answerable(&rid) {
        return None;
    }
    on_tokio(async move {
        let voice = VoiceController::new();
        session.place_teams_call(&voice, rv_core::teams_call::Target::Incoming(rid), &title).await.ok()?;
        Some(Arc::new(JitsiCallSession { voice, naming: None, plugin_call: None, asked: Mutex::default() }))
    })
    .await
}

/// Joins a Slack huddle, starting it when none runs; None to open its page instead.
pub(crate) async fn start_huddle(
    session: Arc<Session>,
    call_url: String,
    title: String,
) -> Option<Arc<JitsiCallSession>> {
    if !rv_core::voice::available() {
        return None;
    }
    on_tokio(async move {
        let call = session.join_huddle(&call_url).await.ok()?;
        let voice = VoiceController::new();
        voice.connect_chime(&title, &call).await.ok()?;
        Some(Arc::new(JitsiCallSession { voice, naming: Some(session), plugin_call: None, asked: Mutex::default() }))
    })
    .await
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct JitsiCallState {
    pub ringing: bool,
    pub progress_label: Option<String>,
    pub connected: bool,
    /// The sidecar lost the call and is joining it again.
    pub reconnecting: bool,
    /// The call is over: hung up here, or lost for good.
    pub ended: bool,
    /// Why it ended, in words; None while it lives or when hung up here.
    pub ended_reason: Option<String>,
    pub microphone: bool,
    pub input_volume: f32,
    pub noise_suppression: bool,
    /// What this side shares, in words, while it does or starts to.
    pub share_label: Option<String>,
    /// Why its share did not start or stopped by itself, in words, until dismissed.
    pub share_notice: Option<String>,
    pub deafened: bool,
    /// This side's camera and screen, as asked.
    pub camera: bool,
    pub sharing: bool,
    /// What the provider lets this side send, once joined.
    pub can_camera: bool,
    pub can_screen: bool,
    /// Everyone in the call, as the Vibez voice page shows them (no photos).
    pub members: Vec<VoiceMember>,
    /// Connected with nobody else in the call (`Snapshot::alone`).
    pub alone: bool,
}

/// The voice sidecar ships with the app: calls run natively, and the settings
/// offer their sounds on every account.
#[uniffi::export]
pub fn voice_available() -> bool {
    rv_core::voice::available()
}

/// Joins the conference at `meeting_url` (kMeet's `?jwt=` included) as
/// `display_name`; None to open the meeting's page instead.
#[uniffi::export]
pub async fn start_jitsi_call(
    meeting_url: String,
    display_name: String,
    title: String,
) -> Option<Arc<JitsiCallSession>> {
    on_tokio(async move {
        let call = rv_core::voice::discover_jitsi(&meeting_url, &display_name).await?;
        let voice = VoiceController::new();
        voice.connect_jitsi(&title, &call).await.ok()?;
        Some(Arc::new(JitsiCallSession { voice, naming: None, plugin_call: None, asked: Mutex::default() }))
    })
    .await
}

#[uniffi::export]
impl JitsiCallSession {
    pub fn dismiss_share_notice(&self) {
        self.voice.dismiss_share_notice();
    }

    pub fn state(&self) -> JitsiCallState {
        let snapshot = self.voice.snapshot();
        let ended_reason = snapshot.ended.as_ref().filter(|e| **e != Ended::Left).map(|e| match e.explained() {
            (key, Some(reason)) => rv_core::i18n::tf(key, &[("reason", reason)]),
            (key, None) => rv_core::i18n::t(key).to_owned(),
        });
        let listening = self.voice.listening();
        JitsiCallState {
            ringing: snapshot.ringing(),
            progress_label: snapshot.progress_label().map(str::to_owned),
            alone: snapshot.alone(),
            input_volume: listening.input_volume,
            noise_suppression: listening.noise_suppression,
            share_label: snapshot.share_label(),
            share_notice: snapshot.share_notice(),
            connected: snapshot.state == ConnectionState::Connected,
            reconnecting: snapshot.state == ConnectionState::Reconnecting,
            ended: snapshot.ended.is_some(),
            ended_reason,
            microphone: snapshot.microphone,
            deafened: snapshot.deafened,
            camera: snapshot.camera,
            sharing: snapshot.sharing,
            can_camera: snapshot.call_video.is_some_and(|(camera, _)| camera),
            can_screen: snapshot.call_video.is_some_and(|(_, screen)| screen),
            members: snapshot
                .participants
                .iter()
                .map(|p| VoiceMember {
                    id: p.identity.clone(),
                    name: if p.local {
                        rv_core::i18n::t("call.you").to_owned()
                    } else {
                        p.name.clone().or_else(|| self.named(&p.identity)).unwrap_or_else(|| p.identity.clone())
                    },
                    local: p.local,
                    muted: p.muted,
                    deafened: p.deafened,
                    speaking: p.speaking,
                    camera: p.camera,
                    screen: p.screen,
                    muted_here: false,
                    avatar: None,
                })
                .collect(),
        }
    }

    pub async fn set_input_volume(&self, volume: f32) {
        let voice = self.voice.clone();
        on_tokio(async move { voice.set_input_volume(volume).await }).await
    }

    pub async fn set_noise_suppression(&self, enabled: bool) {
        let voice = self.voice.clone();
        on_tokio(async move { voice.set_noise_suppression(enabled).await }).await
    }

    pub async fn set_microphone(&self, enabled: bool) {
        let voice = self.voice.clone();
        on_tokio(async move { voice.set_microphone(enabled).await }).await
    }

    pub async fn set_deafened(&self, deafened: bool) {
        let voice = self.voice.clone();
        on_tokio(async move { voice.set_deafened(deafened).await }).await
    }

    /// The default camera on or off.
    pub async fn set_camera(&self, enabled: bool) {
        let voice = self.voice.clone();
        on_tokio(async move { voice.set_camera(enabled).await }).await
    }

    /// What can be shared, screens first. Their thumbnails then come through
    /// `thumbnail`.
    pub async fn sources(&self) -> Result<Vec<VoiceSource>, RvError> {
        let voice = self.voice.clone();
        on_tokio(async move { sources(&voice).await }).await
    }

    pub fn thumbnail(&self, source: String, since: u64) -> Option<VoiceFrame> {
        frame(&self.voice, &thumbnail(&source), VideoSource::Screen, since)
    }

    /// Shares a screen or a window (`source` from `sources`) at this quality.
    pub async fn start_screen_share(&self, source: Option<String>, height: u32, fps: u32) {
        let voice = self.voice.clone();
        let quality = ScreenQuality { height, fps }.clamped();
        on_tokio(async move { voice.start_screen_share(source, Some(quality)).await }).await
    }

    pub async fn stop_screen_share(&self) {
        let voice = self.voice.clone();
        on_tokio(async move { voice.stop_screen_share().await }).await
    }

    /// A member's camera or screen, newer than `since`: its pixels are empty
    /// when no newer frame came. This side's own is its preview.
    pub fn frame(&self, member: String, local: bool, screen: bool, since: u64) -> Option<VoiceFrame> {
        let identity = if local { LOCAL_PREVIEW.to_owned() } else { member };
        frame(&self.voice, &identity, if screen { VideoSource::Screen } else { VideoSource::Camera }, since)
    }

    pub async fn leave(&self) {
        let voice = self.voice.clone();
        on_tokio(async move { voice.disconnect().await }).await
    }
}

impl JitsiCallSession {
    /// Who this id is, once known; the first time an unknown one is seen, reads it.
    fn named(&self, identity: &str) -> Option<String> {
        let session = self.naming.as_ref()?;
        if let Some(call_id) = &self.plugin_call {
            let name = session.plugin_call_person_name(identity);
            if name.is_none() && self.asked.lock().unwrap().insert(identity.to_owned()) {
                let (session, call_id) = (session.clone(), call_id.clone());
                crate::runtime().spawn(async move { session.ensure_plugin_call_people(&call_id).await });
            }
            return name;
        }
        let name = session.huddle_person_name(identity);
        if name.is_none() && self.asked.lock().unwrap().insert(identity.to_owned()) {
            let (session, id) = (session.clone(), identity.to_owned());
            crate::runtime().spawn(async move { session.ensure_huddle_people(vec![id]).await });
        }
        name
    }
}

/// Carries a WhatsApp call natively: answers the one ringing, or calls a
/// person; None when it cannot be carried.
pub(crate) async fn carry_whatsapp(
    session: Arc<rv_core::whatsapp_session::WaSession>,
    target: rv_core::whatsapp_session::WaTarget,
    title: String,
) -> Option<Arc<JitsiCallSession>> {
    if !rv_core::voice::available() {
        return None;
    }
    on_tokio(async move {
        let voice = VoiceController::new();
        session.carry_call(&voice, target, &title).await.ok()?;
        Some(Arc::new(JitsiCallSession { voice, naming: None, plugin_call: None, asked: Mutex::default() }))
    })
    .await
}
