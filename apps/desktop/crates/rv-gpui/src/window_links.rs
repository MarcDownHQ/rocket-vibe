//! Links and notifications followed to their account, room and message, and
//! the room each account goes back to.

use std::sync::Arc;

use gpui_kit::*;
use rv_core::links::RoomLink;
use rv_core::native::notification_navigation::NavigationQueue;
use rv_core::native::notifications;
use rv_core::provider::Chat;
use rv_core::session::{Connection, SessionInfo};
use rv_core::supervisor;
use rv_desktop::accounts::database_path;
use rv_desktop::i18n::t;
use rv_desktop::{config_dir, secrets};

use crate::ui::Tasks;
use crate::window::AppWindow;

fn navigation_queue() -> NavigationQueue {
    NavigationQueue::new(&config_dir())
}

/// A notification to open, or to answer when `text` is there.
#[derive(Clone)]
struct NotificationAction {
    key: String,
    message: String,
    text: Option<String>,
}

#[derive(Default)]
pub struct Navigation {
    /// Bumped by each new destination: a late answer about another is dropped.
    generation: u64,
    /// A room link to open once its account's rooms are there.
    pub link: Option<RoomLink>,
    notification: Option<NotificationAction>,
    /// The saved click in the queue that outlives the app.
    request: Option<String>,
    /// The account and the room it had open the last time.
    last_room: Option<(String, String)>,
    skip_last_room: bool,
}

impl Navigation {
    /// The account startup opens: a saved click's, a link's, else the first
    /// one enabled. None while a click is still being captured from the
    /// keyring: it must persist before startup resumes its account.
    pub fn startup(&self, accounts: &[SessionInfo]) -> Option<Option<usize>> {
        if let Some(action) = &self.notification {
            let captured = self.request.as_ref().is_some_and(|id| navigation_queue().current(id).unwrap_or(false));
            return captured.then(|| notifications::notification_account(&action.key, accounts));
        }
        if let Some(link) = &self.link {
            return Some(rv_core::links::select(link, accounts, None));
        }
        let disabled = rv_core::account_disable::disabled(&config_dir());
        Some(accounts.iter().position(|info| !disabled.contains(&supervisor::key(info))))
    }

    pub fn expect_last_room(&mut self, info: &SessionInfo) {
        let account = rv_core::last_room::account(info);
        let skip = std::mem::take(&mut self.skip_last_room);
        let last = rv_core::last_room::load(&config_dir(), &account).filter(|_| !skip);
        self.last_room = last.map(|rid| (account, rid));
    }
}

fn link_to(info: &SessionInfo, rid: &str, message: Option<String>, root: Option<String>) -> RoomLink {
    RoomLink {
        rid: rid.to_owned(),
        host: rv_core::links::service_url(&info.base_url),
        native: info.native.clone(),
        user_id: Some(info.user_id.clone()),
        message,
        root,
    }
}

impl AppWindow {
    fn unavailable(&self, cx: &mut App) {
        self.toast(t("links.unavailable"), cx);
    }

    fn running_account(&self, key: &str) -> Option<SessionInfo> {
        self.accounts.running().into_iter().find(|info| supervisor::key(info) == key)
    }

    /// The Activity view of every running account.
    pub fn open_activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let accounts = self.accounts.clone();
        cx.work_in(window, async move { accounts.activity() }, |_, activity, window, cx| {
            let app = cx.entity();
            crate::activity_view::open(
                activity,
                move |target, window, cx| app.update(cx, |app, cx| app.open_activity_entry(target, window, cx)),
                window,
                cx,
            );
        });
    }

    /// An Activity entry picked: its account opens, at its message (in its
    /// thread for a reply) or at its room.
    fn open_activity_entry(
        &mut self,
        target: crate::activity_view::Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let account = supervisor::key(&target.account);
        if self.is_open(&account, cx) {
            return self.chat.update(cx, |chat, cx| match target.message {
                Some(id) => chat.open_search_hit(&target.rid, &id, target.thread.as_deref(), window, cx),
                None => chat.open_room(&target.rid, window, cx),
            });
        }
        let Some(info) = self.running_account(&account) else { return self.unavailable(cx) };
        self.cancel_navigation(cx);
        self.navigation.link = Some(link_to(&info, &target.rid, target.message, target.thread));
        self.switch_to_for_link(info, window, cx);
    }

    /// Back or forward reached a room of another account: that account opens on it.
    pub(crate) fn walk_to_account(
        &mut self,
        account: &str,
        rid: &str,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = self.running_account(account) else {
            self.chat.update(cx, |chat, _| chat.forget_history(account));
            return self.unavailable(cx);
        };
        self.cancel_navigation(cx);
        self.chat.update(cx, |chat, _| chat.walked(at));
        if rv_core::whatsapp::is_whatsapp(&info) {
            self.navigation.skip_last_room = true;
            self.switch_to(info, window, cx);
            self.navigation.skip_last_room = false;
            return self.chat.update(cx, |chat, cx| chat.open_room(rid, window, cx));
        }
        self.navigation.link = Some(link_to(&info, rid, None, None));
        self.switch_to_for_link(info, window, cx);
    }

    /// A background account's notification clicked: that account opens on the message.
    pub fn open_background_notification(
        &mut self,
        account: &str,
        rid: &str,
        message: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = (!message.is_empty()).then(|| message.to_owned());
        let show = |this: &Self, window: &mut Window, cx: &mut Context<Self>| {
            this.chat.update(cx, |chat, cx| match &message {
                Some(message) => chat.open_message(rid, message, window, cx),
                None => chat.open_room(rid, window, cx),
            });
        };
        if self.is_open(account, cx) {
            return show(self, window, cx);
        }
        let Some(info) = self.running_account(account) else { return self.unavailable(cx) };
        self.cancel_navigation(cx);
        // No link to follow: the account opens, its rows are there at once.
        if rv_core::whatsapp::is_whatsapp(&info) {
            self.switch_to(info, window, cx);
            return show(self, window, cx);
        }
        self.navigation.link = Some(link_to(&info, rid, message.clone(), None));
        self.switch_to_for_link(info, window, cx);
    }

    /// A `rocketvibe://room/<rid>?host=` link: the room, on the account of
    /// that server (switching to it if another one is open).
    pub fn open_link(&mut self, uri: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((key, message)) = notifications::parse_notification_url(uri) {
            return self.notification_action(NotificationAction { key, message, text: None }, window, cx);
        }
        self.cancel_navigation(cx);
        self.navigation.link = None;
        let Some(link) = rv_core::links::parse(uri) else { return self.unavailable(cx) };
        let current = self.open_account(cx);
        self.navigation.link = Some(link.clone());
        if current.as_ref().is_some_and(|info| rv_core::links::fits(&link, info)) {
            return self.follow_link(false, window, cx);
        }
        cx.work_in(window, secrets::load_all(), move |this, accounts, window, cx| {
            if this.navigation.link.as_ref() != Some(&link) {
                return;
            }
            match rv_core::links::select(&link, &accounts, current.as_ref()) {
                Some(index) => this.switch_to_for_link(accounts[index].clone(), window, cx),
                None => this.toast(t("links.choose_account"), cx),
            }
        });
    }

    /// A notification clicked: `key` as it was shown under.
    pub fn open_notification(&mut self, key: &str, message: &str, window: &mut Window, cx: &mut Context<Self>) {
        if key.starts_with(rv_core::reminders::NOTIFICATION_PREFIX) {
            // One without a link (an id no link can carry) opens nothing.
            if !message.is_empty() {
                self.open_link(message, window, cx);
            }
        } else if key.starts_with("rv-native:") {
            let action = NotificationAction { key: key.to_owned(), message: message.to_owned(), text: None };
            self.notification_action(action, window, cx);
        } else if let Some((account, rid)) = supervisor::notification_target(key) {
            self.open_background_notification(&account, &rid, message, window, cx);
        } else if self.chat.read(cx).native_session().is_none() {
            self.chat.update(cx, |chat, cx| chat.open_message(key, message, window, cx));
        }
    }

    pub fn reply_notification(
        &mut self,
        key: &str,
        message: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if notifications::notification_url(key, message).is_none() || text.trim().is_empty() || text.len() > 32768 {
            return self.unavailable(cx);
        }
        let action =
            NotificationAction { key: key.to_owned(), message: message.to_owned(), text: Some(text.to_owned()) };
        self.notification_action(action, window, cx);
    }

    /// The WhatsApp account and chat a notification comes from: a background
    /// account's (its key names it) or the open one's (the bare chat).
    pub(crate) fn whatsapp_notification(
        &self,
        rid: &str,
        cx: &App,
    ) -> Option<(Arc<rv_core::whatsapp_session::WaSession>, String)> {
        match supervisor::notification_target(rid) {
            Some((account, room)) => match self.accounts.chat(&account)? {
                Chat::WhatsApp(session) => Some((session, room)),
                _ => None,
            },
            None => self.chat.read(cx).whatsapp_session().map(|session| (session, rid.to_owned())),
        }
    }

    pub(crate) fn cancel_navigation(&mut self, cx: &mut App) {
        self.navigation.generation = self.navigation.generation.wrapping_add(1);
        self.navigation.notification = None;
        self.navigation.request = None;
        if navigation_queue().cancel().is_err() {
            self.unavailable(cx);
        }
    }

    fn retire_notification(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.navigation.generation = self.navigation.generation.wrapping_add(1);
        self.navigation.notification = None;
        if let Some(id) = self.navigation.request.take() {
            let _ = navigation_queue().clear(&id);
        }
        if self.chat.read(cx).chat.is_none() {
            self.show_login(None, window, cx);
        }
        self.unavailable(cx);
    }

    fn notification_action(&mut self, action: NotificationAction, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_navigation(cx);
        let generation = self.navigation.generation;
        self.navigation.link = None;
        self.navigation.notification = Some(action.clone());
        let mut request = String::new();
        if action.text.is_none() {
            match navigation_queue().begin() {
                Ok(id) => {
                    request = id.clone();
                    self.navigation.request = Some(id);
                }
                Err(_) => {
                    self.navigation.notification = None;
                    return self.unavailable(cx);
                }
            }
        }
        let native = self.chat.read(cx).native_session().filter(|session| {
            notifications::notification_account(&action.key, std::slice::from_ref(&session.info)).is_some()
        });
        if let Some(native) = native {
            if let Some(text) = &action.text {
                self.navigation.notification = None;
                if native.reply_notification(&action.key, &action.message, text).is_err() {
                    self.unavailable(cx);
                }
                return;
            }
            let captured =
                navigation_queue().capture(&request, &native.info, &native.store, &action.key, &action.message);
            match captured {
                Ok(true) => self.follow_notification(false, window, cx),
                _ => self.retire_notification(window, cx),
            }
            return;
        }
        cx.work_in(window, secrets::load_all(), move |this, accounts, window, cx| {
            if this.navigation.generation != generation {
                return;
            }
            let Some(index) = notifications::notification_account(&action.key, &accounts) else {
                return this.retire_notification(window, cx);
            };
            let info = accounts[index].clone();
            let path = database_path(&info);
            if let Some(text) = &action.text {
                let (key, message) = (&action.key, &action.message);
                let saved = notifications::save_notification_reply(&info, &path, key, message, text);
                this.navigation.notification = None;
                if saved.is_err() {
                    return this.unavailable(cx);
                }
            } else {
                let captured = navigation_queue().capture_saved(&request, &info, &path, &action.key, &action.message);
                if !captured.unwrap_or(false) {
                    return this.retire_notification(window, cx);
                }
            }
            this.switch_to_for_link(info, window, cx);
        });
    }

    /// The click an earlier run saved and did not follow to its end.
    pub(crate) fn resume_navigation(&mut self, cx: &mut App) {
        if self.navigation.notification.is_some() || self.navigation.link.is_some() {
            return;
        }
        match navigation_queue().pending() {
            Ok(Some(saved)) => {
                self.navigation.request = Some(saved.id);
                self.navigation.notification =
                    Some(NotificationAction { key: saved.key, message: saved.message, text: None });
            }
            Ok(None) => {}
            Err(_) => {
                let _ = navigation_queue().cancel();
                self.unavailable(cx);
            }
        }
    }

    fn drop_notification(&mut self, id: &str, cx: &mut App) {
        let _ = navigation_queue().clear(id);
        self.navigation.notification = None;
        self.navigation.request = None;
        self.unavailable(cx);
    }

    pub(crate) fn follow_notification(&mut self, rooms_loaded: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.navigation.notification.clone() else { return };
        // Reply capture owns this action while credentials are loading. A
        // connection event must not turn it into navigation in the meantime.
        if action.text.is_some() {
            return;
        }
        let Some(id) = self.navigation.request.clone() else { return };
        // A reservation is not a captured click. Wait for credential lookup.
        if !navigation_queue().current(&id).unwrap_or(false) {
            return;
        }
        let Some(native) = self.chat.read(cx).native_session() else { return };
        if notifications::notification_account(&action.key, std::slice::from_ref(&native.info)).is_none() {
            return;
        }
        if native.is_closed() || native.status().error.as_deref() == Some("server_identity_changed") {
            return self.drop_notification(&id, cx);
        }
        if native.status().connection != Connection::Online {
            return;
        }
        let rid = action.key.rsplit_once(':').map(|(_, rid)| rid).unwrap_or_default();
        if !self.chat.read(cx).has_room(rid) {
            if rooms_loaded {
                self.drop_notification(&id, cx);
            }
            return;
        }
        self.navigation.notification = None;
        let generation = self.navigation.generation;
        let (session, saved) = (native.clone(), id.clone());
        let resolve = async move { session.resolve_notification_navigation(&navigation_queue(), &saved).await };
        cx.work_in(window, resolve, move |this, target, window, cx| {
            if this.navigation.generation != generation || !this.chat.read(cx).shows_native(&native) {
                return;
            }
            match target {
                Ok(link) => {
                    window.activate_window();
                    this.show_room_link(&link, window, cx);
                    let _ = navigation_queue().clear(&id);
                    this.navigation.request = None;
                }
                Err(_) if navigation_queue().current(&id).unwrap_or(false) => {
                    this.navigation.notification = Some(action);
                    let wait = tokio::time::sleep(std::time::Duration::from_secs(5));
                    cx.work_in(window, wait, move |this, (), window, cx| {
                        if this.navigation.generation == generation {
                            this.follow_notification(false, window, cx);
                        }
                    });
                }
                Err(_) => {
                    this.navigation.request = None;
                    this.unavailable(cx);
                }
            }
        });
    }

    /// Opens the waiting link's room once the rooms of its server are there.
    pub(crate) fn follow_link(&mut self, rooms_loaded: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(info) = self.open_account(cx) else { return };
        self.reopen_last_room(&info, rooms_loaded, window, cx);
        let Some(link) = self.navigation.link.clone().filter(|link| rv_core::links::fits(link, &info)) else { return };
        let native = self.chat.read(cx).native_session();
        let online = native.as_ref().is_some_and(|s| s.status().connection == Connection::Online);
        if !self.chat.read(cx).has_room(&link.rid) {
            if rooms_loaded && online {
                self.navigation.link = None;
                self.unavailable(cx);
            }
            return;
        }
        let Some(native) = native else {
            self.navigation.link = None;
            return self.show_room_link(&link, window, cx);
        };
        if !online {
            return;
        }
        self.navigation.link = None;
        let (generation, session) = (self.navigation.generation, native.clone());
        cx.work_in(window, async move { session.resolve_room_link(link).await }, move |this, link, window, cx| {
            if this.navigation.generation != generation || !this.chat.read(cx).shows_native(&native) {
                return;
            }
            match link {
                Ok(link) => this.show_room_link(&link, window, cx),
                Err(_) => this.unavailable(cx),
            }
        });
    }

    /// Reopens the room the account had open, unless a link or the user opened one first.
    fn reopen_last_room(
        &mut self,
        info: &SessionInfo,
        rooms_loaded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((account, rid)) = self.navigation.last_room.clone() else { return };
        let taken = account != rv_core::last_room::account(info)
            || self.navigation.link.is_some()
            || self.chat.read(cx).current_rid().is_some();
        let there = self.chat.read(cx).has_room(&rid);
        if taken || there || rooms_loaded {
            self.navigation.last_room = None;
        }
        if there && !taken {
            self.chat.update(cx, |chat, cx| chat.open_room(&rid, window, cx));
        }
    }

    fn show_room_link(&mut self, link: &RoomLink, window: &mut Window, cx: &mut Context<Self>) {
        self.chat.update(cx, |chat, cx| {
            match link.root.as_ref().or(link.message.as_ref()) {
                Some(message) => chat.open_message(&link.rid, message, window, cx),
                None => chat.open_room(&link.rid, window, cx),
            }
            if let Some(root) = &link.root {
                chat.open_thread(root, window, cx);
                if let (Some(message), Some(thread)) = (&link.message, &chat.thread) {
                    let list = thread.read(cx).list.clone();
                    list.update(cx, |list, cx| list.reveal(message, cx));
                }
            }
        });
    }
}
