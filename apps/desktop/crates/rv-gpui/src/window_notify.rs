//! The notifications of the account on screen and of the ones in the background.

use std::sync::Arc;

use gpui_kit::*;
use rv_core::notify::Incoming;
use rv_core::provider::Chat;
use rv_core::session::{Session, SessionInfo};
use rv_core::supervisor;
use rv_desktop::i18n::t;
use rv_desktop::server_rail::is_muted;
use rv_native::Event;

use crate::background;
use crate::notifier::{Pictures, pictures};
use crate::reactions;
use crate::ui::{self, Tasks};
use crate::window::AppWindow;

impl AppWindow {
    /// Whether the user looks at that very room.
    fn watching(&self, rid: &str, window: &Window, cx: &App) -> bool {
        let chat = self.chat.read(cx);
        window.is_window_active() && chat.shows_room() && chat.current_rid().as_deref() == Some(rid)
    }

    /// A message for the open account, unless it is in the room on screen.
    pub(crate) fn notify(&mut self, incoming: Incoming, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.chat.read(cx).chat.clone() else { return };
        if is_muted(source.info()) || self.watching(&incoming.rid, window, cx) {
            return;
        }
        let rid = incoming.rid.clone();
        let incoming = match &source {
            Chat::Native(session) => Incoming { rid: session.notification_key(&rid), ..incoming },
            _ => incoming,
        };
        // The author's photo and the message's picture, fetched with the
        // Rocket.Chat or Mattermost session (at most two seconds' wait).
        let session = source.legacy().cloned();
        let ticket = self.notifier.rooms.begin(&incoming.rid);
        let shown = incoming.clone();
        let fetch = async move {
            match session {
                Some(session) => pictures::fetch(session, &incoming).await,
                None => Pictures::default(),
            }
        };
        cx.work_in(window, fetch, move |this, pictures, window, cx| {
            if ticket.upgrade().is_none() || is_muted(source.info()) {
                return;
            }
            let quiet = this.chat.read(cx).native_session().is_some_and(|session| session.quiet_now());
            if this.chat.read(cx).shows(&source) && !quiet && !this.watching(&rid, window, cx) {
                this.notifier.show(&shown, &pictures, cx);
            }
        });
    }

    /// A background account's message, as its own window would show it,
    /// naming its server; a click opens that account on the message.
    pub(crate) fn notify_background(&mut self, info: &SessionInfo, incoming: Incoming, cx: &mut Context<Self>) {
        if is_muted(info) {
            return;
        }
        let key = supervisor::key(info);
        let Some(chat) = self.accounts.chat(&key) else { return };
        let incoming = supervisor::from_account(incoming, info);
        let named = Incoming { rid: supervisor::notification_key(info, &incoming.rid), ..incoming.clone() };
        match chat {
            Chat::Native(session) => {
                if !session.quiet_now() {
                    let incoming = Incoming { rid: session.notification_key(&incoming.rid), ..incoming };
                    self.notifier.show(&incoming, &Pictures::default(), cx);
                }
            }
            Chat::Legacy(session) => {
                let ticket = self.notifier.rooms.begin(&named.rid);
                let source = Chat::Legacy(session.clone());
                let shown = named.clone();
                cx.work(async move { pictures::fetch(session, &named).await }, move |this, pictures, cx| {
                    if ticket.upgrade().is_some()
                        && !this.accounts.is_active(&key)
                        && this.accounts.chat(&key).is_some_and(|chat| chat.same(&source))
                        && !is_muted(source.info())
                    {
                        this.notifier.show(&shown, &pictures, cx);
                    }
                });
            }
            Chat::WhatsApp(_) => self.notifier.show(&named, &Pictures::default(), cx),
        }
    }

    /// What the user did with a notification.
    pub(crate) fn notification_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Open { room, message } => {
                background::present(window, cx);
                self.open_notification(&room, &message, window, cx);
            }
            Event::Reply { room, message, text } => self.answer_notification(&room, &message, text, window, cx),
            Event::React { room, message, shortcode } => self.react_to_notification(&room, message, &shortcode, cx),
            Event::MarkRead { room, .. } => self.read_notification(&room, cx),
        }
    }

    /// The Rocket.Chat or Mattermost session a notification comes from, and
    /// its room: a background account's (its key names it) or the open one's.
    fn notified_session(&self, key: &str, cx: &App) -> Option<(Arc<Session>, String)> {
        match supervisor::notification_target(key) {
            Some((account, room)) => Some((self.accounts.chat(&account)?.legacy()?.clone(), room)),
            None => Some((self.chat.read(cx).chat.as_ref()?.legacy()?.clone(), key.to_owned())),
        }
    }

    fn answer_notification(
        &mut self,
        key: &str,
        message: &str,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if key.starts_with("rv-native:") {
            self.reply_notification(key, message, &text, window, cx);
        } else if let Some((session, room)) = self.whatsapp_notification(key, cx) {
            if session.send(&room, &text, None).is_err() {
                self.toast(t("wa.send_failed"), cx);
            }
        } else if let Some((session, room)) = self.notified_session(key, cx) {
            ui::fire(async move { session.send(&room, &text).await });
        }
    }

    fn react_to_notification(&mut self, key: &str, message: String, shortcode: &str, cx: &mut Context<Self>) {
        if key.starts_with("rv-native:") {
            return;
        }
        if let Some((session, _)) = self.whatsapp_notification(key, cx) {
            reactions::record(&session.info.base_url, &session.info.user_id, shortcode);
            if session.react(&message, rv_core::whatsapp::reaction_glyph(shortcode)).is_err() {
                self.toast(t("wa.action_failed"), cx);
            }
        } else if let Some((session, _)) = self.notified_session(key, cx) {
            reactions::record(&session.info.base_url, &session.info.user_id, shortcode);
            let shortcode = shortcode.to_owned();
            ui::fire(async move {
                if let Err(error) = session.react(&message, &shortcode, true).await {
                    eprintln!("Reaction from a notification not sent: {error}");
                }
            });
        }
    }

    fn read_notification(&mut self, key: &str, cx: &mut Context<Self>) {
        if key.starts_with("rv-native:") {
            return;
        }
        if let Some((session, room)) = self.whatsapp_notification(key, cx) {
            self.notifier.withdraw(key, cx);
            session.mark_read(&room);
        } else if let Some((session, room)) = self.notified_session(key, cx) {
            self.notifier.withdraw(key, cx);
            ui::fire(async move { session.mark_read(&room).await });
        }
    }
}
