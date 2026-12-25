//! The notifications of the account on screen and of the ones in the background.

use gpui_kit::*;
use rv_core::notify::Incoming;
use rv_core::provider::Chat;
use rv_core::session::SessionInfo;
use rv_core::supervisor;
use rv_desktop::server_rail::is_muted;

use crate::notifier::{Pictures, pictures};
use crate::ui::Tasks;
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
        let shown = incoming.clone();
        let fetch = async move {
            match session {
                Some(session) => pictures::fetch(session, &incoming).await,
                None => Pictures::default(),
            }
        };
        cx.work_in(window, fetch, move |this, pictures, window, cx| {
            // The room may have been opened while they came.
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
                let shown = named.clone();
                cx.work(async move { pictures::fetch(session, &named).await }, move |this, pictures, cx| {
                    if !this.accounts.is_active(&key) {
                        this.notifier.show(&shown, &pictures, cx);
                    }
                });
            }
            Chat::WhatsApp(_) => self.notifier.show(&named, &Pictures::default(), cx),
        }
    }
}
