//! A call ringing: on the open account, with its notification while the window
//! is not in front, or on one in the background, and how that one is answered.

use std::sync::Arc;

use gpui_kit::*;
use rv_core::call_ring::IncomingCall;
use rv_core::native::NativeSession;
use rv_core::provider::Chat;
use rv_core::session::{Session, SessionInfo};
use rv_core::supervisor::{self, VoiceCall};
use rv_core::whatsapp_session::{Notice, WaSession, WaTarget};
use rv_desktop::i18n::{t, tf};
use rv_desktop::server_rail::is_muted;
use rv_desktop::sounds::{self, Player, Sound};
use tokio::sync::broadcast::error::RecvError;

use crate::background;
use crate::chat_calls::{Answer, Prompt, ring_prompt};
use crate::native_call::{Call, Opening};
use crate::ui;
use crate::window::AppWindow;

pub struct BackgroundRing {
    key: String,
    id: String,
    prompt: Prompt,
    _tone: Option<Player>,
}

/// Whose call rings, and what answering it takes.
#[derive(Clone)]
enum Ringing {
    /// A Rocket.Chat, Mattermost or Teams call, and its room.
    Call(Arc<Session>, IncomingCall),
    /// A Vibez ring, and its room.
    Voice(Arc<NativeSession>, String),
    /// A WhatsApp call, and its name when this app can carry it.
    WhatsApp(Arc<WaSession>, Option<String>),
}

impl AppWindow {
    pub(crate) fn end_background_ring_of(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.background_ring.as_ref().is_some_and(|ring| ring.key == key) {
            self.end_background_ring(window, cx);
        }
    }

    fn end_background_ring(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ring) = self.background_ring.take() {
            ring.prompt.close(window, cx);
            self.notifier.withdraw_call(cx);
        }
    }

    /// A call from the other member of a direct room rings, or stopped: the
    /// prompt, and a notification while the window is not in front.
    pub(crate) fn on_call_ring(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.chat.read(cx).session() else { return };
        let call = session.incoming_call();
        self.chat.update(cx, |chat, cx| chat.call_ring(&session, call.as_ref(), window, cx));
        match call {
            // A muted account's call shows in the window only, silently.
            Some(call) if !window.is_window_active() && !is_muted(&session.info) => {
                let caller = caller(&session, &call);
                self.notifier.show_call(&call.rid, &call.message_id, &caller, call.accept_label(), cx);
            }
            _ => self.notifier.withdraw_call(cx),
        }
    }

    /// Accept or Decline on the notification of the call that rings.
    pub(crate) fn answer_ring(&mut self, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        background::present(window, cx);
        let background = self.background_ring.as_ref().map(|ring| ring.prompt.clone());
        let open = || self.chat.read(cx).voice.incoming.as_ref().map(|(_, prompt)| prompt.clone());
        let Some(prompt) = background.or_else(open) else { return };
        let answer = if accept { Answer::Accept } else { Answer::Decline };
        window.defer(cx, move |window, cx| prompt.answer(answer, window, cx));
    }

    pub(crate) fn background_call(
        &mut self,
        info: &SessionInfo,
        call: Option<IncomingCall>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = supervisor::key(info);
        match (call, self.accounts.chat(&key)) {
            (Some(call), Some(Chat::Legacy(session))) => {
                let caller = caller(&session, &call);
                let id = call.call_id.clone();
                if self.background_ring.as_ref().is_some_and(|ring| ring.key == key && ring.id != id) {
                    self.end_background_ring(window, cx);
                }
                let rid = call.rid.clone();
                self.ring_background(info, id, &rid, &caller, Ringing::Call(session, call), false, window, cx);
            }
            _ => self.end_background_ring_of(&key, window, cx),
        }
    }

    pub(crate) fn background_voice(
        &mut self,
        info: &SessionInfo,
        call: Option<VoiceCall>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = supervisor::key(info);
        match (call, self.accounts.chat(&key)) {
            (Some(call), Some(Chat::Native(session))) => {
                let quiet = session.quiet_now();
                let ringing = Ringing::Voice(session, call.rid.clone());
                self.ring_background(info, call.id, &call.rid, &call.caller, ringing, quiet, window, cx);
            }
            _ => self.end_background_ring_of(&key, window, cx),
        }
    }

    /// A call ringing on a background account: the prompt names the server,
    /// the ringtone plays (unless that account is in do not disturb), and a
    /// notification shows while the window is not in front. Accepting opens
    /// the account and joins; a second call while one rings is not shown.
    #[allow(clippy::too_many_arguments)]
    fn ring_background(
        &mut self,
        info: &SessionInfo,
        id: String,
        rid: &str,
        caller: &str,
        ringing: Ringing,
        quiet: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A muted account rings nowhere; its call stays on its other devices.
        if self.background_ring.is_some() || self.chat.read(cx).voice.ringing() || is_muted(info) {
            return;
        }
        let server = supervisor::server_label(info);
        let body = tf("voice_session.incoming_on", &[("name", caller), ("server", &server)]);
        // A WhatsApp call this app cannot carry is answered on the phone.
        let accept = match &ringing {
            Ringing::WhatsApp(_, None) => Some("wa.call_on_phone"),
            Ringing::Call(_, call) => call.accept_label(),
            _ => Some("voice_session.accept"),
        };
        let (app, ring, account) = (cx.weak_entity(), id.clone(), info.clone());
        let answer = move |answer: Answer, window: &mut Window, cx: &mut App| {
            let _ = app.update(cx, |app, cx| {
                // Ended elsewhere meanwhile: nothing to answer.
                if app.background_ring.as_ref().is_some_and(|now| now.id == ring) {
                    app.end_background_ring(window, cx);
                    app.answer_background(&account, &ring, &ringing, answer, window, cx);
                }
            });
        };
        let prompt = ring_prompt(body, accept, answer, window, cx);
        let tone = if quiet { None } else { sounds::looped(Sound::Ringtone) };
        self.background_ring = Some(BackgroundRing { key: supervisor::key(info), id, prompt, _tone: tone });
        if !window.is_window_active() {
            let caller = format!("{caller} ({server})");
            self.notifier.show_call(&supervisor::notification_key(info, rid), "", &caller, accept, cx);
        }
    }

    fn answer_background(
        &mut self,
        account: &SessionInfo,
        ring: &str,
        ringing: &Ringing,
        answer: Answer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = ring.to_owned();
        match (ringing.clone(), answer) {
            (Ringing::Call(session, call), Answer::Accept) => {
                session.dismiss_call();
                let room =
                    session.store.room_name(&call.rid).map(|(name, _)| name).or(call.caller_name).unwrap_or_default();
                self.switch_to(account.clone(), window, cx);
                self.chat.update(cx, |chat, cx| chat.accept_call(&session, &id, &room, window, cx));
            }
            (Ringing::Call(session, _), Answer::Decline) => {
                self.chat.update(cx, |chat, cx| chat.decline_call(session, id, window, cx));
            }
            (Ringing::Voice(_, room), Answer::Accept) => {
                self.switch_to(account.clone(), window, cx);
                self.chat.update(cx, |chat, cx| chat.accept_voice_ring(&id, &room, window, cx));
            }
            (Ringing::Voice(session, _), Answer::Decline) => ui::fire(async move { session.decline_ring(&id).await }),
            (Ringing::WhatsApp(session, _), Answer::Decline) => session.reject_call(&id),
            (Ringing::WhatsApp(session, Some(name)), Answer::Accept) => {
                let chat = self.chat.downgrade();
                let on_phone = move |cx: &mut App| {
                    let _ = chat.update(cx, |chat, cx| chat.toast(t("wa.call_on_phone"), cx));
                };
                Opening::new(Call::WhatsApp(session, WaTarget::Incoming(id)), &name, on_phone).open(cx);
            }
            (Ringing::WhatsApp(_, None), Answer::Accept) => {}
        }
    }

    /// Each running WhatsApp account's calls ring here, open or in the
    /// background, until they end.
    pub(crate) fn watch_whatsapp_calls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for info in self.accounts.running() {
            let Some(Chat::WhatsApp(session)) = self.accounts.chat(&supervisor::key(&info)) else { continue };
            let watched = Arc::as_ptr(&session) as usize;
            if !self.call_watches.insert(watched) {
                continue;
            }
            let mut notices = session.notices();
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    let notice = match notices.recv().await {
                        Ok(notice) => notice,
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    };
                    let heard = this
                        .update_in(cx, |this, window, cx| this.whatsapp_notice(&info, &session, notice, window, cx));
                    if heard.is_err() {
                        return;
                    }
                }
                let _ = this.update(cx, |this, _| this.call_watches.remove(&watched));
            })
            .detach();
        }
    }

    fn whatsapp_notice(
        &mut self,
        info: &SessionInfo,
        session: &Arc<WaSession>,
        notice: Notice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match notice {
            Notice::Ring(call, name) => {
                let carried = rv_core::voice::available().then(|| name.clone());
                let rid = if call.group.is_empty() { &call.from } else { &call.group };
                let ringing = Ringing::WhatsApp(session.clone(), carried);
                self.ring_background(info, call.id.clone(), rid, &name, ringing, false, window, cx);
            }
            Notice::RingEnded(id) if self.background_ring.as_ref().is_some_and(|ring| ring.id == id) => {
                self.end_background_ring(window, cx);
            }
            _ => {}
        }
    }
}

/// Who calls, else the room they call from.
fn caller(session: &Session, call: &IncomingCall) -> String {
    let room = || session.store.room_name(&call.rid).map(|(name, _)| name);
    call.caller_name.clone().or_else(room).unwrap_or_default()
}
