//! A call carried natively for the SwiftUI app (Rocket.Chat's Jitsi provider,
//! kChat's kMeet, Slack's huddles, WhatsApp's calls), as GTK's `native_call.rs` does: a voice
//! controller of its own and its `rv-voice` sidecar, with cameras and a shared
//! screen where the provider carries them. `start_jitsi_call`
//! and `Chat::start_huddle_call` answer None when the call cannot be joined, and
//! the app then opens its page.
use crate::native_voice::{VoiceFrame, VoiceMember, VoiceSource, frame, sources};
use crate::{RvError, on_tokio};
use rv_core::session::Session;
use rv_core::teams_call::WindowCall;
use rv_core::voice::{
    ConnectionState, Ended, HoldAction, LOCAL_PREVIEW, ScreenQuality, TransferAction, VideoSource, VoiceController,
    thumbnail,
};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

#[derive(uniffi::Object)]
pub struct JitsiCallSession {
    voice: VoiceController,
    teams: Option<WindowCall>,
    /// The account of a call whose provider sends only ids (a Slack huddle), which names them.
    naming: Option<Arc<Session>>,
    /// A Mattermost call's id, whose people are named by its session ids.
    plugin_call: Option<String>,
    asked: Mutex<HashSet<String>>,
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
            naming: Some(session),
            plugin_call: Some(call_id),
            ..JitsiCallSession::new(voice)
        }))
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
        Some(Arc::new(JitsiCallSession { naming: Some(session), ..JitsiCallSession::new(voice) }))
    })
    .await
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CallTransferTarget {
    pub id: String,
    pub name: String,
    pub label: String,
    pub confirmation: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct JitsiCallState {
    pub transfer_peer: Option<String>,
    pub transfer_label: Option<String>,
    pub transfer_button: Option<String>,
    pub can_cancel_transfer: bool,
    pub ringing: bool,
    pub progress_label: Option<String>,
    pub hold_label: Option<String>,
    pub hold_button: Option<String>,
    pub resume_button: Option<String>,
    pub back_button: Option<String>,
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
    pub sharing_live: bool,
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
        Some(Arc::new(JitsiCallSession::new(voice)))
    })
    .await
}

#[uniffi::export]
impl JitsiCallSession {
    pub fn is_teams(&self) -> bool {
        self.teams.is_some()
    }

    pub fn teams_outgoing(&self) -> bool {
        self.teams.as_ref().is_some_and(WindowCall::outgoing)
    }

    pub fn teams_room(&self) -> Option<String> {
        self.teams.as_ref()?.chat().map(|(_, room)| room)
    }

    pub fn teams_retry_label(&self) -> Option<String> {
        Some(self.teams.as_ref()?.retry()?.retry_label().to_owned())
    }

    pub fn retry_teams(&self, title: String) -> Option<Arc<Self>> {
        self.voice.snapshot().ended?;
        Some(Self::teams(self.teams.as_ref()?.retry()?, title))
    }

    pub async fn teams_link(&self) -> Option<String> {
        let call = self.teams.clone()?;
        on_tokio(async move { call.link().await }).await
    }

    pub fn choose_transfer(&self) {
        self.voice.transfer_action(TransferAction::Choose);
    }

    pub fn cancel_transfer(&self) {
        self.voice.transfer_action(TransferAction::Cancel);
    }

    pub fn confirm_transfer(&self, peer: String, target: CallTransferTarget) {
        self.voice.confirm_transfer(&peer, target.id, target.name);
    }

    pub async fn transfer_targets(&self, peer: String, query: String) -> Option<Vec<CallTransferTarget>> {
        let call = self.teams.clone()?;
        let snapshot = self.voice.snapshot();
        if snapshot.transfer_peer() != Some(&peer) {
            return None;
        }
        on_tokio(async move {
            let results = call.transfer_targets(&snapshot, &query).await.ok()?;
            Some(
                results
                    .into_iter()
                    .map(|t| CallTransferTarget {
                        id: t.id,
                        name: t.name,
                        label: t.label,
                        confirmation: t.confirmation,
                    })
                    .collect(),
            )
        })
        .await
    }

    pub fn hold_call(&self) {
        self.voice.hold_action(HoldAction::Hold);
    }

    pub fn resume_call(&self) {
        self.voice.hold_action(HoldAction::Resume);
    }

    pub fn back_to_call(&self) {
        self.voice.hold_action(HoldAction::Back);
    }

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
            transfer_peer: snapshot.transfer_peer().map(str::to_owned),
            transfer_label: snapshot.transfer_label(),
            transfer_button: snapshot.transfer_button().map(str::to_owned),
            can_cancel_transfer: snapshot.can_cancel_transfer(),
            ringing: snapshot.ringing(),
            progress_label: snapshot.progress_label().map(str::to_owned),
            hold_label: snapshot.hold_label(),
            hold_button: snapshot.hold_button(HoldAction::Hold).map(str::to_owned),
            resume_button: snapshot.hold_button(HoldAction::Resume).map(str::to_owned),
            back_button: snapshot.hold_button(HoldAction::Back).map(str::to_owned),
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
            sharing_live: self.teams.is_some() && snapshot.sharing_live(),
            can_camera: snapshot.call_controls().0,
            can_screen: snapshot.call_controls().1,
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

    pub fn screen_presenter(&self) -> Option<String> {
        self.voice.screen_presenter()
    }

    pub async fn start_screen_share(&self, source: Option<String>, height: u32, fps: u32, presenter: Option<String>) {
        let voice = self.voice.clone();
        let quality = ScreenQuality { height, fps }.clamped();
        on_tokio(async move { voice.start_screen_share_replacing(source, Some(quality), presenter).await }).await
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
    fn new(voice: VoiceController) -> Self {
        Self { voice, teams: None, naming: None, plugin_call: None, asked: Mutex::default() }
    }

    pub(crate) fn teams(call: WindowCall, title: String) -> Arc<Self> {
        let voice = VoiceController::new();
        let attempt = voice.attempt();
        let session = Arc::new(Self { teams: Some(call.clone()), ..Self::new(voice.clone()) });
        crate::runtime().spawn(async move { call.place(&voice, attempt, &title).await });
        session
    }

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
        Some(Arc::new(JitsiCallSession::new(voice)))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use rv_core::session::SessionInfo;
    use rv_core::teams_call::Target;
    use std::{path::Path, time::Duration};

    fn offline() -> Arc<Session> {
        let info = SessionInfo {
            base_url: "http://127.0.0.1:0".into(),
            user_id: "me".into(),
            username: "me".into(),
            auth_token: String::new(),
            native: None,
            mattermost: None,
            slack: None,
            teams: None,
        };
        Session::start_on(info, Path::new(":memory:"), None).unwrap()
    }

    #[tokio::test]
    async fn early_failure_has_a_reason_and_retry_keeps_the_card_room() {
        let session = offline();
        let card = WindowCall::card(session.clone(), "meeting".into(), "card".into());
        let first = JitsiCallSession::teams(card, "Room".into());
        let mut changes = first.voice.changes();
        if !first.state().ended {
            tokio::time::timeout(Duration::from_secs(3), changes.recv()).await.unwrap().unwrap();
        }
        let failed = first.state();
        assert!(failed.ended && !failed.connected);
        assert!(failed.ended_reason.as_ref().is_some_and(|text| !text.is_empty()));
        assert_eq!(first.teams_retry_label().as_deref(), Some("call.join_again"));
        let next = first.retry_teams("Room".into()).unwrap();
        assert!(!Arc::ptr_eq(&first, &next));
        assert_eq!(next.teams_room().as_deref(), Some("meeting"));
        assert!(!next.teams_outgoing());
        assert_eq!(first.state().ended_reason, failed.ended_reason);
        next.leave().await;
        session.shutdown();
    }

    #[tokio::test]
    async fn no_retry_during_placement_or_for_an_invitation_without_a_chat() {
        let session = offline();
        let mut call = JitsiCallSession::new(VoiceController::new());
        assert_eq!(call.teams_retry_label(), None);
        call.teams = Some(WindowCall::profile(session.clone(), "person".into()));
        assert!(call.teams_outgoing());
        assert_eq!(call.teams_retry_label().as_deref(), Some("call.again"));
        assert!(call.retry_teams("Person".into()).is_none());
        call.teams = Some(WindowCall::new(session.clone(), Target::Incoming("teams-ring:temporary".into())));
        assert_eq!(call.teams_retry_label(), None);
        assert_eq!(call.teams_room(), None);
        assert_eq!(call.teams_link().await, None);
        session.shutdown();
    }
}
