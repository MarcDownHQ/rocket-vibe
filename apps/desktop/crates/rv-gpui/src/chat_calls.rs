//! Calls of the open account: joining them, each the way its provider allows,
//! and the prompt of one that rings. Escape and clicks outside keep the prompt
//! ringing until an answer or the call ending elsewhere.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{DialogFooter, DialogId};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::call_ring::IncomingCall;
use rv_core::mattermost::translate::{PLUGIN_CALL, is_kmeet};
use rv_core::session::Session;
use rv_core::teams_call::Target;
use rv_core::voice::NativeCall;
use rv_desktop::i18n::{t, tf};
use rv_desktop::server_rail::is_muted;
use rv_desktop::sounds::Sound;

use crate::background;
use crate::call_window;
use crate::chat::ChatPage;
use crate::native_call::{Call, Names, Opening};
use crate::style::{self, fs, readable};
use crate::ui::{self, Tasks};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Accept,
    Decline,
}

type OnAnswer = Rc<dyn Fn(Answer, &mut Window, &mut App)>;

/// The prompt of a ringing call, and what its buttons do.
#[derive(Clone)]
pub struct Prompt {
    id: DialogId,
    answer: OnAnswer,
}

impl Prompt {
    /// Answers as its buttons do, from the call's notification.
    pub fn answer(&self, answer: Answer, window: &mut Window, cx: &mut App) {
        (self.answer)(answer, window, cx);
    }

    pub fn close(self, window: &mut Window, cx: &mut App) {
        window.close_dialog_by_id(self.id, cx);
    }
}

/// Whoever shows it closes it, on the answer too.
pub fn ring_prompt(
    body: String,
    accept: Option<&'static str>,
    answer: impl Fn(Answer, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Prompt {
    if background::hidden() && accept != Some("call.end_and_answer") {
        background::present(window, cx);
    }
    let body = match accept {
        Some(_) => body,
        None => format!("{body}\n{}", t("call.decline_only")),
    };
    let body = SharedString::from(body);
    let answer: OnAnswer = Rc::new(move |action, window, cx| {
        if action != Answer::Accept || accept.is_some() {
            answer(action, window, cx);
        }
    });
    let buttons = answer.clone();
    let id = window.open_dialog(cx, move |dialog, window, _| {
        let (ok, declined, accepted) = (buttons.clone(), buttons.clone(), buttons.clone());
        dialog
            .title(div().w_full().text_center().child(readable(t("voice_session.incoming"))))
            .centered()
            .w(px(if accept == Some("call.end_and_answer") { 460. } else { 340. })
                .min(window.viewport_size().width - px(32.)))
            .overlay_closable(false)
            .keyboard(false)
            .close_button(false)
            .on_ok(move |_, window, cx| {
                ok(Answer::Accept, window, cx);
                false
            })
            .on_cancel(|_, _, _| false)
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(fs(14.))
                    .text_color(rgb(style::MUTED))
                    .child(readable(body.clone())),
            )
            // Accept comes first, so that Enter answers, and shows last.
            .footer(
                DialogFooter::new().child(
                    div()
                        .flex()
                        .flex_row_reverse()
                        .w_full()
                        .gap(px(8.))
                        .when_some(accept, |row, label| {
                            row.child(
                                Button::new("accept")
                                    .primary()
                                    .flex_1()
                                    .h(px(40.))
                                    .label(t(label))
                                    .on_click(move |_, window, cx| accepted(Answer::Accept, window, cx)),
                            )
                        })
                        .child(
                            Button::new("decline")
                                .danger()
                                .flex_1()
                                .h(px(40.))
                                .label(t("voice_session.decline"))
                                .on_click(move |_, window, cx| declined(Answer::Decline, window, cx)),
                        ),
                ),
            )
    });
    Prompt { id, answer }
}

impl ChatPage {
    /// Shows, keeps or closes the prompt to match the session's ringing call.
    pub fn call_ring(
        &mut self,
        session: &Arc<Session>,
        call: Option<&IncomingCall>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.voice.incoming.as_ref().map(|(id, _)| id.as_str());
        if shown != call.map(|call| call.call_id.as_str()) {
            self.close_call_ring(window, cx);
            if let Some(call) = call {
                self.call_prompt(session, call, window, cx);
            }
        }
        // A muted account's call shows its prompt silently.
        self.voice.set_tone(call.filter(|_| !is_muted(&session.info)).map(|_| Sound::Ringtone));
    }

    /// The account is going: its call stops ringing here.
    pub fn end_call_ring(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.voice.incoming.is_some() {
            self.close_call_ring(window, cx);
            self.voice.set_tone(None);
        }
    }

    fn close_call_ring(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, prompt)) = self.voice.incoming.take() {
            prompt.close(window, cx);
        }
    }

    fn call_prompt(
        &mut self,
        session: &Arc<Session>,
        call: &IncomingCall,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let room = session.store.room_name(&call.rid).map(|(name, _)| name).unwrap_or_default();
        let caller = call.caller_name.clone().unwrap_or_else(|| room.clone());
        let room = if room.is_empty() { caller.clone() } else { room };
        let accept = call.accept_label();
        let (page, session, id) = (cx.weak_entity(), session.clone(), call.call_id.clone());
        let answer = move |answer: Answer, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| page.answer_call(&session, &id, &room, answer, window, cx));
        };
        let body = tf("voice_session.incoming_from", &[("name", &caller)]);
        self.voice.incoming = Some((call.call_id.clone(), ring_prompt(body, accept, answer, window, cx)));
    }

    fn answer_call(
        &mut self,
        session: &Arc<Session>,
        id: &str,
        room: &str,
        answer: Answer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.voice.incoming.as_ref().is_none_or(|(shown, _)| shown != id) {
            return;
        }
        self.end_call_ring(window, cx);
        match answer {
            Answer::Accept => {
                session.dismiss_call();
                self.accept_call(session, id, room, window, cx);
            }
            Answer::Decline => self.decline_call(session.clone(), id.to_owned(), window, cx),
        }
    }

    pub fn decline_call(&self, session: Arc<Session>, id: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.work_in(window, async move { session.decline_call_notice(&id).await }, |this, notice, _, cx| {
            if let Some(text) = notice {
                this.toast(text, cx);
            }
        });
    }

    /// Joins a call that rang: a Teams call answered natively when it can be, any
    /// other the way its call card's Join does.
    pub fn accept_call(
        &mut self,
        session: &Arc<Session>,
        id: &str,
        room: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !(rv_core::voice::available() && session.teams_call_answerable(id)) {
            return self.join_ringing_call(session, id, room, window, cx);
        }
        let (back, rid, title) = (session.clone(), id.to_owned(), room.to_owned());
        let fallback = self.later(cx, move |page, window, cx| page.join_ringing_call(&back, &rid, &title, window, cx));
        Opening::new(Call::Account(session.clone(), Target::Incoming(id.to_owned())), room, fallback)
            .chat(session, (!id.starts_with(rv_core::call_ring::TEAMS_RING_PREFIX)).then(|| id.to_owned()))
            .open(cx);
    }

    fn join_ringing_call(
        &mut self,
        session: &Arc<Session>,
        id: &str,
        room: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (session, id, room) = (session.clone(), id.to_owned(), room.to_owned());
        let teams_room = session.info.teams.is_some().then(|| id.clone());
        cx.work_in(window, async move { session.join_call(&id).await }, move |this, url, window, cx| match url {
            // The room that rang may not be the one open: no chat beside it, but a
            // Teams call is that room's.
            Ok(url) => this.open_call_in(&url, &room, teams_room, window, cx),
            Err(_) => this.toast(t("call.failed"), cx),
        });
    }

    /// Something for this page to do once a call's own window gave up.
    fn later(
        &self,
        cx: &Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl FnOnce(&mut App) + 'static {
        let page = cx.weak_entity();
        move |cx| {
            let _ = page.update(cx, |page, cx| page.in_window(run, cx));
        }
    }

    /// A call, its window beside the chat of `rid` when known.
    pub fn open_call_in(
        &mut self,
        url: &str,
        room: &str,
        rid: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session();
        if url.starts_with(PLUGIN_CALL) {
            return self.open_plugin_call(url, room, window, cx);
        }
        if let Some(session) = session.clone().filter(|s| s.info.teams.is_some()) {
            return self.open_teams_call(&session, url, room, rid, window, cx);
        }
        if let Some(session) = session.clone().filter(|s| s.info.slack.is_some()) {
            return self.open_huddle(session, url, room, rid, window, cx);
        }
        // A Rocket.Chat call on a Jitsi Meet server and a kChat kMeet call run
        // natively; any other provider keeps the meeting's page.
        match session.filter(|s| s.info.mattermost.is_none() || is_kmeet(url)) {
            Some(session) => self.open_jitsi(session, url, room, rid, window, cx),
            None => self.open_call_window(url, room, cx),
        }
    }

    fn open_teams_call(
        &mut self,
        session: &Arc<Session>,
        url: &str,
        room: &str,
        rid: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rid = rid
            .or_else(|| self.current_rid())
            .filter(|rid| rv_core::voice::available() && session.teams_call_possible(rid));
        let Some(rid) = rid else { return call_window::teams_elsewhere(url, window, cx) };
        let starts = rv_core::teams::translate::is_call_start(url);
        let target = if starts { Target::Room(rid.clone()) } else { Target::Join(rid.clone()) };
        let page = url.to_owned();
        let fallback = self.later(cx, move |_, window, cx| call_window::teams_elsewhere(&page, window, cx));
        Opening::new(Call::Account(session.clone(), target), room, fallback).chat(session, Some(rid)).open(cx);
    }

    fn open_huddle(
        &mut self,
        session: Arc<Session>,
        url: &str,
        room: &str,
        rid: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !rv_core::voice::available() {
            return self.open_huddle_page(session, url, room, window, cx);
        }
        let (joining, target) = (session.clone(), url.to_owned());
        let (url, room) = (url.to_owned(), room.to_owned());
        cx.work_in(window, async move { joining.join_huddle(&target).await }, move |this, call, window, cx| {
            let call = match call {
                Ok(call) => call,
                Err(e) => {
                    eprintln!("Huddle not joined natively ({}), opening its page", e.message);
                    return this.open_huddle_page(session, &url, &room, window, cx);
                }
            };
            let (lookup, fetch) = (session.clone(), session.clone());
            let names = Names::new(
                move |id| lookup.huddle_person_name(id),
                move |ids| {
                    let fetch = fetch.clone();
                    ui::fire(async move { fetch.ensure_huddle_people(ids).await });
                },
            );
            let (back, title) = (session.clone(), room.clone());
            let fallback = this.later(cx, move |page, window, cx| {
                page.toast(t("call.native_fallback"), cx);
                page.open_huddle_page(back, &url, &room, window, cx);
            });
            Opening::new(Call::Sidecar(NativeCall::Chime(call)), &title, fallback)
                .names(names)
                .chat(&session, rid)
                .open(cx);
        });
    }

    fn open_jitsi(
        &mut self,
        session: Arc<Session>,
        url: &str,
        room: &str,
        rid: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (target, name) = (url.to_owned(), session.info.username.clone());
        let (url, room) = (url.to_owned(), room.to_owned());
        cx.work_in(
            window,
            async move { rv_core::voice::discover_jitsi(&target, &name).await },
            move |this, call, _, cx| {
                let Some(call) = call else { return this.open_call_window(&url, &room, cx) };
                let (title, meeting) = (room.clone(), url.clone());
                let fallback = this.later(cx, move |page, _, cx| {
                    page.toast(t("call.native_fallback"), cx);
                    page.open_call_window(&url, &room, cx);
                });
                let mut opening = Opening::new(Call::Sidecar(NativeCall::Jitsi(call)), &title, fallback);
                if is_kmeet(&meeting) {
                    let owner = session.clone();
                    opening = opening.closed(move |_| ui::fire(async move { owner.finish_meeting(&meeting).await }));
                }
                opening.chat(&session, rid).open(cx);
            },
        );
    }

    /// A Mattermost Calls plugin call, carried natively; it has no page of its own
    /// to fall back to, so a failure is told.
    fn open_plugin_call(&mut self, call_id: &str, room: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session() else { return };
        if !rv_core::voice::available() {
            return self.toast(t("call.failed"), cx);
        }
        let (joining, target) = (session.clone(), call_id.to_owned());
        let (call_id, room) = (call_id.to_owned(), room.to_owned());
        cx.work_in(window, async move { joining.join_mattermost_call(&target).await }, move |this, call, _, cx| {
            let call = match call {
                Ok(call) => call,
                Err(e) => {
                    eprintln!("Mattermost call not joined ({})", e.message);
                    return this.toast(t("call.failed"), cx);
                }
            };
            let (lookup, fetch) = (session.clone(), session.clone());
            let names = Names::new(
                move |id| lookup.plugin_call_person_name(id),
                move |_| {
                    let (fetch, asked) = (fetch.clone(), call_id.clone());
                    ui::fire(async move { fetch.ensure_plugin_call_people(&asked).await });
                },
            );
            let fallback = this.later(cx, |page, _, cx| page.toast(t("call.failed"), cx));
            let channel = call.channel_id.clone();
            Opening::new(Call::Sidecar(NativeCall::Mattermost(call)), &room, fallback)
                .names(names)
                .chat(&session, Some(channel))
                .open(cx);
        });
    }

    /// A huddle's page: in a call window signed in with the session, else in an
    /// app window of the browser signed in the same way, else the plain call window.
    fn open_huddle_page(
        &mut self,
        session: Arc<Session>,
        url: &str,
        room: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(not(target_os = "linux"))]
        if let Some(cookie) = session.huddle_cookie() {
            if !call_window::open_slack(url, room, &cookie, cx) {
                self.toast(t("call.in_browser"), cx);
            }
            return;
        }
        let (target, url, room) = (url.to_owned(), url.to_owned(), room.to_owned());
        cx.work_in(window, async move { session.open_huddle_window(&target).await }, move |this, opened, _, cx| {
            match opened {
                #[cfg(target_os = "linux")]
                Ok(browser) => rv_desktop::call_browser::name_window(&browser, &url),
                #[cfg(not(target_os = "linux"))]
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Signed-in huddle window not opened: {}", e.message);
                    this.open_call_window(&url, &room, cx);
                }
            }
        });
    }

    fn open_call_window(&mut self, url: &str, room: &str, cx: &mut Context<Self>) {
        if let Some(session) = self.session().filter(|s| s.info.mattermost.is_some() && is_kmeet(url)) {
            let link = url.to_owned();
            let finish = move |_: &mut App| ui::fire(async move { session.finish_meeting(&link).await });
            return call_window::open_meeting(url, room, finish, cx);
        }
        if !call_window::open(url, room, cx) {
            self.toast(t("call.in_browser"), cx);
        }
    }
}
