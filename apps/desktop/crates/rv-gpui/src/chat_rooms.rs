//! Ways into a room other than the list: people, channels, search, links,
//! and what a room's header opens.

use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::rooms::Found;
use rv_core::store::MessageRow;
use rv_desktop::i18n::t;

use crate::chat::{ChatPage, OpenRoom};
use crate::chat_native::native_error_key;
use crate::ui::Tasks;
use crate::{
    activity_view, details, discussions, export, forward, gallery, local_search, marked, new_channel, reminders,
    spotlight, switcher, threads,
};

impl ChatPage {
    /// The rooms are read again and `rid` opens.
    pub fn open_new_room(&mut self, rid: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.load_rooms(false, cx);
        self.open_room(rid, window, cx);
    }

    /// The quick room switcher (Ctrl+K): the room picked among the account's opens.
    pub fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        switcher::open(self, window, cx);
    }

    /// Forwarding (Rocket.Chat): the room picked in a dialog opens, and the
    /// message's permalink goes there as a quote, through the outbox.
    pub fn forward_message(&mut self, row: &MessageRow, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(open)) = (self.session(), self.current.clone()) else { return };
        let (page, id, expected) = (cx.weak_entity(), row.id.clone(), session.clone());
        let picked = move |target: &str, window: &mut Window, cx: &mut App| {
            let (session, open, id, target) = (expected.clone(), open.clone(), id.clone(), target.to_owned());
            let _ = page.update(cx, |page, cx| {
                if !page.shows_session(&session) {
                    return;
                }
                page.user_navigation(cx);
                page.open_room(&target, window, cx);
                cx.work(
                    async move { session.forward(&open.kind, open.slug.as_deref(), &open.rid, &id, &target).await },
                    |page, sent, cx| {
                        if sent.is_err() {
                            page.toast(t("forward.failed"), cx);
                        }
                    },
                );
            });
        };
        forward::open(session, self.rooms.clone(), picked, window, cx);
    }

    /// "Start a discussion" (a message's menu, `source`) or "New discussion"
    /// (the room's information): the dialog, then the new room opens.
    pub fn start_discussion(&mut self, source: Option<&MessageRow>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(rid)) = (self.session(), self.current_rid()) else { return };
        if !session.discussions_available() {
            return;
        }
        let (page, expected) = (cx.weak_entity(), session.clone());
        let created = move |created: Option<&str>, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| match created {
                Some(rid) if page.shows_session(&expected) => {
                    page.user_navigation(cx);
                    page.open_new_room(rid, window, cx);
                }
                Some(_) => {}
                None => page.toast(t("discussion.failed"), cx),
            });
        };
        discussions::create(session, &rid, source, created, window, cx);
    }

    /// The account's pending reminders; a row opens its message the way its
    /// notification would (`AppWindow::open_link`).
    pub fn open_reminders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(info) = self.chat.as_ref().map(|chat| chat.info().clone()) else { return };
        reminders::list(&info, window, cx);
    }

    /// The settings of the open account.
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::settings::open(self, window, cx);
    }

    pub fn new_conversation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        spotlight::open(self, window, cx);
    }

    /// Opens the direct conversation with the people picked together: the
    /// DM for one, the group DM for more.
    pub fn go_to_group(&mut self, mut usernames: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if usernames.len() == 1 {
            let username = usernames.remove(0);
            return self.go_to(Found::User { id: String::new(), username, name: None }, window, cx);
        }
        self.user_navigation(cx);
        let Some(session) = self.session() else { return };
        cx.work_in(window, async move { session.open_group_dm(&usernames).await }, |this, rid, window, cx| match rid {
            Ok(rid) => this.open_new_room(&rid, window, cx),
            Err(e) if e.status == 201 && e.error.as_deref() == Some("group_chat_answer") => {
                this.toast(t("group_dm.no_id"), cx);
            }
            Err(e) if e.status >= 400 => {
                this.toast(format!("{} (HTTP {})", t("spotlight.open_failed"), e.status), cx);
            }
            Err(_) => this.toast(t("spotlight.open_failed"), cx),
        });
    }

    /// "Create a channel": the Vibez server's dialog, or Rocket.Chat's
    /// (`new_channel.rs`); the new room opens.
    pub fn create_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.native_session().is_some() {
            return self.native_conversation(false, window, cx);
        }
        let Some(session) = self.session().filter(|s| s.channels_creatable()) else { return };
        let page = cx.weak_entity();
        // The room opens unless the user went elsewhere meanwhile (another
        // room, another account), as the Vibez server's dialog does.
        let create = move |name: String, private: bool, _voice: bool, window: &mut Window, cx: &mut App| {
            let (page, session) = (page.clone(), session.clone());
            let navigation = page
                .update(cx, |page, cx| {
                    page.user_navigation(cx);
                    page.navigation_generation
                })
                .ok();
            window.spawn(cx, async move |cx| {
                let expected = session.clone();
                let rid = rv_desktop::on_tokio(async move { session.create_channel(&name, private).await })
                    .await
                    .map_err(|e| rv_core::rocketchat::actions::creation_refusal(&e))?;
                let _ = page.update_in(cx, |page, window, cx| {
                    if Some(page.navigation_generation) == navigation && page.shows_session(&expected) {
                        page.open_new_room(&rid, window, cx);
                    }
                });
                Ok(())
            })
        };
        new_channel::open(&self.account_key().unwrap_or_default(), create, window, cx);
    }

    /// A person: their DM, created if needed. A channel: joined if needed. Then opened.
    pub fn go_to(&mut self, found: Found, window: &mut Window, cx: &mut Context<Self>) {
        self.user_navigation(cx);
        let navigation = self.navigation_generation;
        match self.chat.clone() {
            // WhatsApp: a person's or group's chat opens at once, listed until its first message.
            Some(Chat::WhatsApp(session)) => {
                let (jid, name) = match found {
                    Found::User { id, name, .. } => (id, name.unwrap_or_default()),
                    Found::Room { id, name, .. } => (id, name),
                };
                session.start_chat(&jid, &name);
                self.open_new_room(&jid, window, cx);
            }
            Some(Chat::Native(session)) => {
                let expected = session.clone();
                cx.work_in(
                    window,
                    async move {
                        match found {
                            Found::User { id, username, .. } if id.is_empty() => session.direct(&username).await,
                            Found::User { id, .. } => session.direct_user(&id).await,
                            Found::Room { id, .. } => session.join_public(&id).await,
                        }
                    },
                    move |this, rid, window, cx| {
                        if this.navigation_generation != navigation || !this.shows_native(&expected) {
                            return;
                        }
                        match rid {
                            Ok(rid) => this.open_new_room(&rid, window, cx),
                            Err(e) => this.toast(
                                t(match e.code() {
                                    "room_rate_limited" | "membership_limit" | "member_membership_limit" => {
                                        native_error_key(e.code())
                                    }
                                    _ => "spotlight.open_failed",
                                }),
                                cx,
                            ),
                        }
                    },
                );
            }
            Some(Chat::Legacy(session)) => {
                let known = matches!(&found, Found::Room { id, .. } if self.has_room(id));
                cx.work_in(
                    window,
                    async move {
                        match found {
                            Found::User { username, .. } => session.open_dm(&username).await,
                            Found::Room { id, .. } if known => Ok(id),
                            Found::Room { id, .. } => session.join_channel(&id).await.map(|()| id),
                        }
                    },
                    |this, rid, window, cx| match rid {
                        Ok(rid) => this.open_new_room(&rid, window, cx),
                        Err(e) => this.toast(format!("{} ({})", t("spotlight.open_failed"), e.message), cx),
                    },
                );
            }
            None => {}
        }
    }

    /// A `#channel` in a message: open it, joining first if I am not in it.
    pub fn open_room_named(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.user_navigation(cx);
        let known =
            self.rooms.iter().find(|r| r.slug.as_deref() == Some(name) || r.name == name).map(|r| r.rid.clone());
        if let Some(rid) = known {
            return self.open_room(&rid, window, cx);
        }
        let Some(session) = self.session() else { return };
        let name = name.to_owned();
        cx.work_in(window, async move { session.room_by_name(&name).await }, |this, info, window, cx| match info {
            Ok(info) => this.go_to(Found::Room { id: info.id, name: info.name, kind: info.kind }, window, cx),
            Err(_) => this.toast(t("spotlight.open_failed"), cx),
        });
    }

    /// The room header: who it is with, or what the room is.
    pub fn show_room_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(chat), Some(open)) = (self.chat.clone(), self.current.clone()) else { return };
        match chat {
            // A WhatsApp person's chat shows their profile; a group, its media and files.
            Chat::WhatsApp(_) if open.rid.ends_with("@g.us") => self.show_room_files(&open.rid, true, window, cx),
            Chat::WhatsApp(_) => self.profile_dialog(&open.rid, true, Some(&open.rid), window, cx),
            Chat::Native(session) => {
                if session.profiles_available()
                    && let Ok(Some(peer)) = session.store.direct_peer(&open.rid)
                {
                    return self.profile_dialog(&peer.user.id, true, Some(&open.rid), window, cx);
                }
                if session.supported_features().iter().any(|feature| feature == "room_info") {
                    details::native_room_info(self, &session, &open.rid, window, cx);
                }
            }
            Chat::Legacy(session) => match (&open.dm_other_uid, open.kind.as_str()) {
                (Some(uid), "d") => self.profile_dialog(uid, true, Some(&open.rid), window, cx),
                _ => details::room_info(self, &session, &open, window, cx),
            },
        }
    }

    pub fn show_profile(&mut self, key: &str, by_id: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_dialog(key, by_id, None, window, cx);
    }

    /// A profile; `room`, the direct conversation it was opened from.
    pub fn profile_dialog(
        &mut self,
        key: &str,
        by_id: bool,
        room: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        details::profile(self, key, by_id, room, window, cx);
    }

    /// Calls the person of a profile: their DM first.
    pub fn call_person(&mut self, found: Found, window: &mut Window, cx: &mut Context<Self>) {
        let Found::User { id, username, .. } = found else { return };
        match self.chat.clone() {
            Some(Chat::Native(session)) => {
                let expected = session.clone();
                cx.work_in(
                    window,
                    async move {
                        if id.is_empty() { session.direct(&username).await } else { session.direct_user(&id).await }
                    },
                    move |this, rid, window, cx| {
                        if !this.shows_native(&expected) {
                            return;
                        }
                        match rid {
                            Ok(rid) => {
                                this.load_rooms(false, cx);
                                let ring = expected.voice_participants(&rid).is_empty();
                                this.join_voice(&rid, ring, window, cx);
                            }
                            Err(_) => this.toast(t("voice_session.join_failed"), cx),
                        }
                    },
                );
            }
            Some(Chat::Legacy(session)) => {
                let room = username.clone();
                if session.info.teams.is_some() {
                    return crate::native_call::Opening::teams(
                        rv_core::teams_call::WindowCall::profile(session, username),
                        &room,
                    )
                    .open(cx);
                }
                cx.work_in(
                    window,
                    async move {
                        let rid = session.open_dm(&username).await?;
                        session.start_call(&rid).await.map(|url| (url, rid))
                    },
                    move |this, call, window, cx| match call {
                        Ok((url, rid)) => this.open_call_in(&url, &room, Some(rid), window, cx),
                        Err(_) => this.toast(t("call.failed"), cx),
                    },
                );
            }
            _ => {}
        }
    }

    /// The room header's camera.
    pub fn call_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(rid), room) = (self.current_rid(), self.current_name()) else { return };
        match self.chat.clone() {
            Some(Chat::Native(_)) => self.voice_call(window, cx),
            Some(Chat::WhatsApp(session)) => self.whatsapp_call(session, &rid, &room, window, cx),
            Some(Chat::Legacy(session)) if session.info.teams.is_some() => {
                crate::native_call::Opening::teams(
                    rv_core::teams_call::WindowCall::new(session, rv_core::teams_call::Target::Room(rid)),
                    &room,
                )
                .open(cx);
            }
            Some(Chat::Legacy(session)) => {
                cx.work_in(
                    window,
                    async move { session.start_call(&rid).await },
                    move |this, url, window, cx| match url {
                        Ok(url) => this.open_call(&url, &room, window, cx),
                        Err(_) => this.toast(t("call.failed"), cx),
                    },
                );
            }
            None => {}
        }
    }

    pub fn open_call(&mut self, url: &str, room: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_call_in(url, room, self.current_rid(), window, cx);
    }

    /// Search across rooms, on the device: a hit opens its room at the
    /// message, or the thread of a reply. Not on Vibez servers, whose
    /// private conversations keep their own search per room.
    pub fn open_local_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session() else { return };
        let (page, expected) = (cx.weak_entity(), session.clone());
        let picked = move |rid: &str, id: &str, thread: Option<&str>, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                if page.shows_session(&expected) {
                    page.open_search_hit(rid, id, thread, window, cx);
                }
            });
        };
        local_search::open(session, picked, window, cx);
    }

    /// A Teams account's activity feed; an entry opens its room at the
    /// message, or the thread of a reply.
    pub fn open_teams_activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session() else { return };
        let (page, expected) = (cx.weak_entity(), session.clone());
        let go = move |target: activity_view::Target, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| match &target.message {
                Some(id) if page.shows_session(&expected) => {
                    page.open_search_hit(&target.rid, id, target.thread.as_deref(), window, cx);
                }
                _ => {}
            });
        };
        activity_view::teams(session, go, window, cx);
    }

    /// The search of the open room.
    pub fn open_room_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(chat), Some(rid)) = (self.chat.clone(), self.current_rid()) else { return };
        details::search(self, chat, &rid, window, cx);
    }

    /// The pinned and starred messages of the open room.
    pub fn open_marked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(chat), Some(rid)) = (self.chat.clone(), self.current_rid()) else { return };
        let (page, expected) = (cx.weak_entity(), chat.clone());
        let go = move |id: &str, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                if page.shows(&expected) {
                    page.jump_to(id, cx);
                }
            });
        };
        marked::open(chat, &rid, go, window, cx);
    }

    /// The threads of the open room.
    pub fn open_threads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(rid)) = (self.session(), self.current_rid()) else { return };
        let (page, expected) = (cx.weak_entity(), session.clone());
        let go = move |root: &str, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                if page.shows_session(&expected) {
                    page.open_thread(root, window, cx);
                }
            });
        };
        threads::open(session, &rid, go, window, cx);
    }

    /// The room's media and files, with "Export chat" when `exports`. A Vibez
    /// private room shows what its open private view holds: its files are nowhere else.
    pub fn show_room_files(&mut self, rid: &str, exports: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.clone() else { return };
        let private = self.native_session().is_some() && self.open_private(rid).is_some();
        let local = private.then(|| rv_core::room_files::of_rows(self.crypto.rows().iter()));
        gallery::open(self, chat, rid, local, exports, window, cx);
    }

    fn open_private(&self, rid: &str) -> Option<&OpenRoom> {
        self.current.as_ref().filter(|open| open.rid == rid && open.encrypted)
    }

    /// "Export chat" for `rid`. A Vibez private room exports what its open
    /// private view can read: its messages are nowhere else.
    pub fn show_export(&mut self, rid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.clone() else { return };
        let title = self
            .current
            .as_ref()
            .filter(|open| open.rid == rid)
            .map_or_else(|| rid.to_owned(), |open| open.name.clone());
        let mut access = None;
        if self.native_session().is_some() && self.open_private(rid).is_some() {
            access = self.crypto.access();
            if access.is_none() {
                return self.toast(t("export.reason.private_history"), cx);
            }
        }
        export::start(chat, rid, &title, access, window, cx);
    }
}
