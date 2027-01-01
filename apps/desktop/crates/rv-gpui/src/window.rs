//! The app's window: the signed-in accounts, the one on screen, the sign-in
//! page, and what each account says.

use std::cell::Cell;
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::provider::{Chat, ChatEvent};
use rv_core::session::{Session, SessionEvent, SessionInfo};
use rv_core::supervisor::{self, AccountNotice, Notice, Supervisor};
use rv_desktop::accounts::{database_path, start_chat};
use rv_desktop::i18n::{t, tf};
use rv_desktop::{config_dir, on_tokio, runtime, secrets, server_rail};

use crate::chat::{ChatPage, PageEvent};
use crate::login::{LoginEvent, LoginPage};
use crate::notifier::Notifier;
use crate::rail::{Rail, RailEvent};
use crate::style;
use crate::style::Sans;
use crate::title_bar::titled;
use crate::ui::{self, MenuItem, PopupLayer, Tasks};
use crate::window_links::Navigation;
use crate::window_rings::BackgroundRing;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Starting,
    Login,
    Chat,
}

pub struct AppWindow {
    pub(crate) page: Page,
    /// Has the keys when nothing in the window does.
    focus: FocusHandle,
    pub login: Entity<LoginPage>,
    pub chat: Entity<ChatPage>,
    pub(crate) rail: Entity<Rail>,
    popups: Entity<PopupLayer>,
    db_path: Option<PathBuf>,
    forward: Option<tokio::task::JoinHandle<()>>,
    /// The account to go back to while another one is being added.
    previous: Option<SessionInfo>,
    pub(crate) notifier: Rc<Notifier>,
    /// A WhatsApp unlink in flight: its own end is not an expiry.
    unlinking: bool,
    /// Links and notifications waiting for their account's rooms.
    pub(crate) navigation: Navigation,
    /// Every signed-in account's session, the open one and the others.
    pub(crate) accounts: Supervisor,
    pub(crate) background_ring: Option<BackgroundRing>,
    /// The WhatsApp accounts whose calls are listened to, by session.
    pub(crate) call_watches: HashSet<usize>,
    /// Shows the accounts again when the earliest timed mute ends.
    mute_timer: Option<Task<()>>,
    /// The accounts being signed out from the rail (`logout_account`).
    leaving: HashSet<String>,
    room: Option<String>,
    unread: usize,
}

#[derive(Default)]
struct Current(Option<(WeakEntity<AppWindow>, AnyWindowHandle)>);

impl Global for Current {}

/// The app's window, once it is open.
pub fn app(cx: &App) -> Option<(Entity<AppWindow>, AnyWindowHandle)> {
    let (app, window) = cx.try_global::<Current>()?.0.as_ref()?;
    Some((app.upgrade()?, *window))
}

/// The chat page of the app's window.
pub fn chat(cx: &App) -> Option<Entity<ChatPage>> {
    app(cx).map(|(app, _)| app.read(cx).chat.clone())
}

/// Runs with the app's window, from a place that has none.
pub fn with(cx: &mut App, run: impl FnOnce(&mut AppWindow, &mut Window, &mut Context<AppWindow>) + 'static) {
    let Some((app, handle)) = app(cx) else { return };
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, cx| app.update(cx, |app, cx| run(app, window, cx)));
    });
}

type Choice = Box<dyn Fn(&mut AppWindow, &mut Window, &mut Context<AppWindow>)>;

/// A burst of Vibez changes folded into one refresh.
#[derive(Default)]
struct Refresh {
    changes: u32,
    /// The rooms the live traffic touched; None once any change asks for everything.
    rooms: Option<BTreeSet<String>>,
}

impl Refresh {
    fn fold(&mut self, rooms: Option<Vec<String>>) {
        if self.changes == 0 {
            self.rooms = Some(Default::default());
        }
        self.changes += 1;
        match (rooms, self.rooms.as_mut()) {
            (Some(rooms), Some(touched)) => touched.extend(rooms),
            _ => self.rooms = None,
        }
    }
}

impl AppWindow {
    #[cfg(target_os = "linux")]
    pub(crate) fn paste_into_composer(&self, window: &mut Window, cx: &mut App) -> bool {
        if !self.focus.is_focused(window) || crate::ui::popup_open(window, cx) {
            return false;
        }
        let chat = self.chat.read(cx);
        let composer = chat.composer_of(chat.thread.is_some(), cx);
        let focus = composer.read(cx).field.read(cx).focus_handle(cx);
        if chat.whatsapp.sending || !focus.is_rendered(window) {
            return false;
        }
        focus.focus(window, cx);
        window.dispatch_action(Box::new(gpui_kit::component::input::Paste), cx);
        true
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        server_rail::initialize_visibility(&config_dir());
        let login = cx.new(|cx| LoginPage::new(window, cx));
        let chat = cx.new(|cx| ChatPage::new(window, cx));
        let rail = chat.read(cx).rail.clone();
        cx.set_global(Current(Some((cx.weak_entity(), window.window_handle()))));
        cx.subscribe_in(&login, window, |this, _, event: &LoginEvent, window, cx| match event {
            LoginEvent::SignedIn(info) => {
                this.previous = None;
                this.start_session((**info).clone(), window, cx);
            }
            LoginEvent::Cancel => this.cancel_add(window, cx),
        })
        .detach();
        cx.subscribe_in(&chat, window, |this, _, event: &PageEvent, window, cx| this.page_event(event, window, cx))
            .detach();
        cx.subscribe_in(&rail, window, |this, rail, event: &RailEvent, window, cx| match event {
            RailEvent::Switch(info) if rail.read(cx).is_disabled(&supervisor::key(info)) => {
                this.confirm_enable(info.clone(), window, cx);
            }
            RailEvent::Switch(info) => this.switch_to(info.clone(), window, cx),
            RailEvent::Add => this.add_account(window, cx),
            RailEvent::Toggle => this.hide_rail(!server_rail::hidden(), cx),
            RailEvent::Menu(info, at) => this.rail_menu(info.clone(), *at, window, cx),
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx)).detach();
        cx.observe_window_activation(window, |this, window, cx| {
            let active = window.is_window_active();
            this.chat.update(cx, |chat, cx| {
                // WhatsApp: online while the window is in front.
                chat.whatsapp_presence(window);
                if active {
                    chat.window_activated(window, cx);
                }
            });
            if active {
                // Mutes ended while the computer slept (the timer counts awake
                // time), or changed by the SwiftUI app: the rail follows.
                this.apply_mutes(cx);
            }
        })
        .detach();
        let (accounts, mut notices) = {
            let _guard = runtime().enter();
            Supervisor::new(runtime().handle().clone(), Arc::new(start_chat))
        };
        cx.spawn_in(window, async move |this, cx| {
            while let Some(notice) = notices.recv().await {
                if this.update_in(cx, |this, window, cx| this.on_notice(notice, window, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        let notifier = Notifier::new(cx);
        notifier.set_call_handler(|accept, cx| with(cx, move |app, window, cx| app.answer_ring(accept, window, cx)));
        crate::reminders::start(notifier.clone(), cx);
        let mut this = AppWindow {
            page: Page::Starting,
            focus,
            login,
            chat,
            rail,
            popups: PopupLayer::new(window, cx),
            db_path: None,
            forward: None,
            previous: None,
            notifier,
            unlinking: false,
            navigation: Default::default(),
            accounts,
            background_ring: None,
            call_watches: HashSet::new(),
            mute_timer: None,
            leaving: HashSet::new(),
            room: None,
            unread: 0,
        };
        this.apply_mutes(cx);
        this
    }

    fn page_event(&mut self, event: &PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PageEvent::Logout => self.logout(window, cx),
            PageEvent::RoomChanged(name) => {
                self.room = name.clone();
                self.retitle(window);
            }
            PageEvent::Unread(rooms) => {
                self.unread = *rooms;
                self.retitle(window);
            }
            PageEvent::RoomOpened(rid) => {
                let Some(info) = self.open_account(cx) else { return };
                rv_core::last_room::save(&config_dir(), &rv_core::last_room::account(&info), rid);
                self.notifier.withdraw(&supervisor::notification_key(&info, rid), cx);
                let native = self.chat.read(cx).native_session();
                self.notifier.withdraw(&native.map_or_else(|| rid.clone(), |s| s.notification_key(rid)), cx);
            }
            PageEvent::WalkAccount { account, at, rid } => self.walk_to_account(account, rid, *at, window, cx),
            PageEvent::UserNavigation => {
                self.cancel_navigation(cx);
                self.navigation.link = None;
            }
            PageEvent::RoomsLoaded => {
                self.follow_link(true, window, cx);
                self.follow_notification(true, window, cx);
            }
            PageEvent::Activity => self.open_activity(window, cx),
        }
    }

    /// Hides or shows the server rail, now and at the next launch.
    pub fn hide_rail(&mut self, hide: bool, cx: &mut Context<Self>) {
        server_rail::set_hidden(hide);
        self.rail.update(cx, |_, cx| cx.notify());
        self.chat.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// "(unread rooms) room - RocketVibe": the desktop's view of the unread total.
    fn title(&self) -> String {
        let name = self.room.as_ref().map_or("RocketVibe".to_owned(), |name| format!("{name} - RocketVibe"));
        match self.unread {
            0 => name,
            n => format!("({n}) {name}"),
        }
    }

    fn retitle(&self, window: &mut Window) {
        window.set_window_title(&self.title());
    }

    pub fn toast(&self, text: impl Into<SharedString>, cx: &mut App) {
        let (chat, text) = (self.chat.clone(), text.into());
        chat.update(cx, |chat, cx| chat.toast(text, cx));
    }

    /// The open account's info, whichever server it speaks to.
    pub fn open_account(&self, cx: &App) -> Option<SessionInfo> {
        self.chat.read(cx).chat.as_ref().map(|chat| chat.info().clone())
    }

    pub(crate) fn is_open(&self, key: &str, cx: &App) -> bool {
        self.open_account(cx).is_some_and(|open| supervisor::key(&open) == key)
    }

    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::updater::startup(cx);
        self.resume_navigation(cx);
        // Sign-outs an earlier run could not tell the server about.
        ui::fire(secrets::replay_logouts());
        cx.spawn_in(window, async move |this, cx| {
            let mut accounts = on_tokio(secrets::load_all()).await;
            // The device the earlier WhatsApp window linked becomes an account, once.
            if let Some(adopted) = crate::whatsapp_link::adopt_pilot(&accounts).await {
                accounts.push(adopted);
            }
            let _ = this.update_in(cx, |this, window, cx| {
                // A callback or permalink received while loading the keyring owns
                // startup. The default account must not overwrite its selection.
                if this.chat.read(cx).chat.is_some() {
                    return;
                }
                let Some(target) = this.navigation.startup(&accounts) else { return };
                match target.map(|at| accounts[at].clone()) {
                    Some(info) => this.start_session(info, window, cx),
                    None => {
                        this.show_login(None, window, cx);
                        this.refresh_rail(window, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn show_login(&mut self, error: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let back = self.previous.is_some();
        self.login.update(cx, |login, cx| login.show(error, back, window, cx));
        self.page = Page::Login;
        cx.notify();
    }

    /// Hears the account's events (`Chat::events`) for as long as it is still
    /// the one on screen. A burst of reloads, as the Vibez server sends them,
    /// becomes one.
    fn listen(&mut self, visible: Chat, window: &mut Window, cx: &mut Context<Self>) {
        let (mut events, forward) = {
            let _guard = runtime().enter();
            visible.events()
        };
        self.forward = Some(forward);
        cx.spawn_in(window, async move |this, cx| {
            while let Some(first) = events.recv().await {
                let mut burst = vec![first];
                while let Ok(event) = events.try_recv() {
                    burst.push(event);
                }
                let goes_on = this.update_in(cx, |this, window, cx| {
                    let mut refresh = Refresh::default();
                    for event in burst {
                        if !this.chat.read(cx).shows(&visible) {
                            return false;
                        }
                        match event {
                            ChatEvent::Reload => refresh.fold(None),
                            ChatEvent::Rooms(rooms) => refresh.fold(Some(rooms)),
                            event => {
                                if !this.on_event(event, window, cx) {
                                    return false;
                                }
                            }
                        }
                    }
                    if refresh.changes > 0 {
                        this.reload_account(&refresh, window, cx);
                    }
                    true
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// How a Vibez change shows: the page reloads, or only the room list
    /// when the live traffic of the burst left the open room alone; pending
    /// links, notifications to follow and withdrawn notifications are looked
    /// at again either way.
    fn reload_account(&mut self, refresh: &Refresh, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.chat.clone();
        match chat.read(cx).chat.clone() {
            Some(Chat::Native(session)) => {
                let open = chat.read(cx).current_rid();
                let whole = refresh.rooms.as_ref().is_none_or(|rooms| open.is_some_and(|rid| rooms.contains(&rid)));
                chat.update(cx, |chat, cx| {
                    if whole { chat.on_native_change(window, cx) } else { chat.on_native_rooms(window, cx) }
                });
                self.follow_link(false, window, cx);
                self.follow_notification(false, window, cx);
                for key in session.withdrawn_notifications() {
                    self.notifier.withdraw(&key, cx);
                }
            }
            Some(Chat::Legacy(_)) => chat.update(cx, |chat, cx| chat.reload_all(cx)),
            Some(Chat::WhatsApp(_)) => {
                chat.update(cx, |chat, cx| chat.on_whatsapp_change(window, cx));
                self.whatsapp_rail_photos(cx);
                self.follow_notification(false, window, cx);
            }
            None => {}
        }
    }

    /// One event of the account on screen; false once the account is over.
    fn on_event(&mut self, event: ChatEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let chat = self.chat.clone();
        let session = match event {
            ChatEvent::Changed(change) => {
                chat.update(cx, |chat, cx| chat.on_change(&change, window, cx));
                return true;
            }
            ChatEvent::Incoming(incoming) => {
                self.notify(incoming, window, cx);
                return true;
            }
            ChatEvent::Reload | ChatEvent::Rooms(_) => return true,
            ChatEvent::Session(event) => event,
        };
        match session {
            SessionEvent::Connection(connection) => chat.update(cx, |chat, cx| chat.set_connection(connection, cx)),
            SessionEvent::CallsLost => chat.update(cx, |_, cx| cx.notify()),
            SessionEvent::Typing(rid) => chat.update(cx, |chat, cx| chat.on_typing(&rid, cx)),
            SessionEvent::Presence => chat.update(cx, |chat, cx| chat.on_presence(cx)),
            SessionEvent::Upload(rid) => chat.update(cx, |chat, cx| chat.on_upload(&rid, cx)),
            SessionEvent::Avatar => chat.update(cx, |chat, cx| chat.on_avatar(cx)),
            SessionEvent::Incoming(incoming) => self.notify(*incoming, window, cx),
            SessionEvent::Private { rid, text, attachments, post_id } => chat.update(cx, |chat, cx| {
                chat.on_private(&rid, &text, attachments.as_deref(), post_id.as_deref(), window, cx);
            }),
            SessionEvent::CallRing => self.on_call_ring(window, cx),
            SessionEvent::Threads(root) => chat.update(cx, |chat, cx| chat.on_threads(root, window, cx)),
            SessionEvent::E2e => {
                chat.update(cx, |chat, cx| chat.on_e2e(cx));
                if let Some(session) = chat.read(cx).session() {
                    let (info, key) = (session.info.clone(), session.e2e_export());
                    ui::fire(async move { secrets::save_e2e(&info, key.as_deref()).await });
                }
            }
            // A WhatsApp account being unlinked here ends through `logout`.
            SessionEvent::Expired if self.unlinking => {}
            SessionEvent::Expired => {
                let expired = self.open_account(cx);
                self.stop_session(true, window, cx);
                if let Some(info) = &expired {
                    crate::translation::forget(info, cx);
                    crate::reminders::forget(info, cx);
                }
                cx.work_in(
                    window,
                    async move {
                        if let Some(info) = expired {
                            secrets::remove(&info).await;
                            secrets::forget_whatsapp(&info).await;
                        }
                        secrets::load_all().await.into_iter().next()
                    },
                    |this, next, window, cx| {
                        this.previous = next;
                        this.show_login(Some(t("login.expired").to_owned()), window, cx);
                    },
                );
                return false;
            }
        }
        true
    }

    /// The account on screen: its session already running in the background,
    /// else a new one.
    fn start_session(&mut self, info: SessionInfo, window: &mut Window, cx: &mut Context<Self>) {
        self.login.update(cx, |login, cx| login.leave(window, cx));
        self.stop_session(false, window, cx);
        let key = supervisor::key(&info);
        self.end_background_ring_of(&key, window, cx);
        self.navigation.expect_last_room(&info);
        match self.accounts.open(&info) {
            Ok(chat) => {
                crate::badge::set_open(Some(key), cx);
                self.db_path = chat.whatsapp().is_none().then(|| database_path(&info));
                self.chat.update(cx, |page, cx| page.set_chat(Some(chat.clone()), window, cx));
                let rings = chat.legacy().is_some_and(|session| session.incoming_call().is_some());
                self.listen(chat, window, cx);
                self.page = Page::Chat;
                self.refresh_rail(window, cx);
                // A call that started ringing while the account was in the background.
                if rings {
                    self.on_call_ring(window, cx);
                }
                cx.notify();
            }
            Err(error) if info.native.is_some() => self.show_login(Some(error), window, cx),
            Err(error) => self.show_login(Some(tf("login.no_database", &[("error", &error)])), window, cx),
        }
    }

    /// The rail's accounts and which one is open, read again from the
    /// keyring; every one of them is kept connected.
    pub(crate) fn refresh_rail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.open_account(cx);
        self.rail.update(cx, |rail, cx| rail.set_active(current.as_ref(), cx));
        cx.work_in(window, secrets::load_for_rail(), |this, accounts, window, cx| {
            let config = config_dir();
            rv_core::account_disable::retain(&config, &accounts);
            let disabled = rv_core::account_disable::disabled(&config);
            {
                let _guard = runtime().enter();
                this.accounts.sync(&rv_core::account_disable::enabled(&accounts, &disabled));
            }
            this.rail.update(cx, |rail, cx| {
                rail.set_disabled(disabled);
                rail.set_accounts(accounts, cx);
            });
            this.whatsapp_rail_photos(cx);
            this.watch_whatsapp_calls(window, cx);
        });
    }

    /// The photos of the WhatsApp accounts running, on their rail tiles.
    fn whatsapp_rail_photos(&mut self, cx: &mut Context<Self>) {
        for info in self.accounts.running() {
            let key = supervisor::key(&info);
            if let Some(Chat::WhatsApp(session)) = self.accounts.chat(&key)
                && let Some(photo) = session.photo(&info.user_id)
            {
                self.rail.update(cx, |rail, cx| rail.set_photo(&secrets::account_key(&info), &photo, cx));
            }
        }
    }

    /// What an account in the background has to say.
    fn on_notice(&mut self, notice: AccountNotice, window: &mut Window, cx: &mut Context<Self>) {
        let key = notice.key();
        match notice.notice {
            Notice::Unread(badge) => {
                self.rail.update(cx, |rail, cx| rail.set_unread(&key, badge, cx));
                crate::badge::set_account(&key, Some(badge), cx);
            }
            Notice::Read(rooms) => {
                for rid in rooms {
                    self.notifier.withdraw(&supervisor::notification_key(&notice.info, &rid), cx);
                    if self.accounts.is_active(&key) {
                        self.notifier.withdraw(&rid, cx);
                    }
                }
            }
            // Opened meanwhile: its window speaks for it now.
            _ if self.accounts.is_active(&key) => {}
            Notice::Incoming(incoming) => self.notify_background(&notice.info, incoming, cx),
            Notice::Call(call) => self.background_call(&notice.info, call, window, cx),
            Notice::Voice(call) => self.background_voice(&notice.info, call, window, cx),
            Notice::Expired => {
                self.rail.update(cx, |rail, cx| rail.forget_unread(&key, cx));
                crate::badge::set_account(&key, None, cx);
                self.end_background_ring_of(&key, window, cx);
            }
        }
    }

    /// A rail button's menu: the server administration (the open account,
    /// for an administrator), mute for a while or unmute, then log out, in
    /// red, last.
    fn rail_menu(&mut self, info: SessionInfo, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let admin = if self.is_open(&supervisor::key(&info), cx) { self.chat.read(cx).admin() } else { None };
        let Some(admin) = admin else { return self.show_rail_menu(&info, false, at, window, cx) };
        cx.work_in(window, async move { admin.is_admin().await }, move |this, admin, window, cx| {
            this.show_rail_menu(&info, admin, at, window, cx);
        });
    }

    fn show_rail_menu(
        &mut self,
        info: &SessionInfo,
        admin: bool,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use rv_core::account_mute::{Mute, MuteFor};
        let app = cx.entity();
        let act = |run: Choice| {
            let app = app.clone();
            move |window: &mut Window, cx: &mut App| app.update(cx, |app, cx| run(app, window, cx))
        };
        let mut items = Vec::new();
        if admin {
            items.push(MenuItem::plain(
                t("admin.title"),
                act(Box::new(|app, window, cx| app.chat.update(cx, |chat, cx| chat.open_admin(window, cx)))),
            ));
        }
        match server_rail::mute_of(info) {
            Some(mute) => {
                items.push(MenuItem::heading(match mute {
                    Mute::Forever => t("mute.muted").to_owned(),
                    Mute::Until(end) => {
                        let when = crate::rows::local(end).format("%d/%m %H:%M").to_string();
                        tf("mute.muted_until", &[("when", &when)])
                    }
                }));
                let info = info.clone();
                items.push(MenuItem::plain(
                    t("mute.unmute"),
                    act(Box::new(move |app, _, cx| {
                        server_rail::unmute(&info);
                        app.apply_mutes(cx);
                    })),
                ));
            }
            None => {
                items.push(MenuItem::heading(t("mute.title")));
                items.extend(MuteFor::ALL.into_iter().map(|choice| {
                    let info = info.clone();
                    MenuItem::plain(
                        t(choice.label()),
                        act(Box::new(move |app, _, cx| {
                            server_rail::mute(&info, choice.until(&chrono::Local::now()));
                            app.apply_mutes(cx);
                        })),
                    )
                }));
            }
        }
        if info.teams.is_some() {
            let (key, running) = (secrets::account_key(info), supervisor::key(info));
            let kept = rv_core::keep_online::kept(&config_dir(), &key);
            items.push(MenuItem::plain(
                t(if kept { "presence.stop_keeping" } else { "presence.keep" }),
                act(Box::new(move |app, _, _| {
                    rv_core::keep_online::set(&config_dir(), &key, !kept);
                    if let Some(Chat::Legacy(session)) = app.accounts.chat(&running) {
                        let _guard = runtime().enter();
                        session.set_keep_online(!kept);
                    }
                })),
            ));
        }
        let disabled = self.rail.read(cx).is_disabled(&supervisor::key(info));
        let target = info.clone();
        items.push(MenuItem::plain(
            t(if disabled { "rail.enable" } else { "rail.disable" }),
            act(Box::new(move |app, window, cx| app.set_account_disabled(target.clone(), !disabled, window, cx))),
        ));
        let target = info.clone();
        items.push(
            MenuItem::plain(
                t("rail.logout"),
                act(Box::new(move |app, window, cx| app.confirm_logout(target.clone(), window, cx))),
            )
            .danger(),
        );
        ui::menu(at, items, window, cx);
    }

    /// Shows the muted accounts as muted (rail, app badge), and again when
    /// the earliest timed mute ends.
    pub fn apply_mutes(&mut self, cx: &mut Context<Self>) {
        let (keys, next) = server_rail::mutes();
        self.rail.update(cx, |rail, cx| rail.set_muted(keys.clone(), cx));
        crate::badge::set_muted(keys, cx);
        self.mute_timer = next.map(|end| {
            let wait = (end - chrono::Utc::now().timestamp_millis()).max(0) as u64 + 500;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(wait)).await;
                let _ = this.update(cx, |this, cx| this.apply_mutes(cx));
            })
        });
    }

    /// Disables an account (kept on the rail, not connected) or enables it
    /// again. The open one leaves the screen first, for the next enabled
    /// account or, without one, the login page.
    pub fn set_account_disabled(
        &mut self,
        info: SessionInfo,
        disable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = supervisor::key(&info);
        rv_core::account_disable::set(&config_dir(), &key, disable);
        if !disable {
            self.refresh_rail(window, cx);
            self.switch_to(info, window, cx);
            return;
        }
        self.end_background_ring_of(&key, window, cx);
        self.rail.update(cx, |rail, cx| rail.forget_unread(&key, cx));
        crate::badge::set_account(&key, None, cx);
        if !self.is_open(&key, cx) {
            self.refresh_rail(window, cx);
            return;
        }
        self.stop_session(false, window, cx);
        cx.work_in(window, secrets::load_for_rail(), |this, accounts, window, cx| {
            let disabled = rv_core::account_disable::disabled(&config_dir());
            match accounts.into_iter().find(|info| !disabled.contains(&supervisor::key(info))) {
                Some(next) => this.switch_to(next, window, cx),
                None => {
                    this.show_login(None, window, cx);
                    this.refresh_rail(window, cx);
                }
            }
        });
    }

    /// A disabled account's tile: asked first, then enabled and opened.
    fn confirm_enable(&mut self, info: SessionInfo, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        ui::confirm(
            tf("rail.enable_title", &[("server", &supervisor::server_label(&info))]),
            t("rail.enable_body"),
            t("rail.enable"),
            false,
            move |window, cx| {
                app.update(cx, |app, cx| app.set_account_disabled(info.clone(), false, window, cx));
            },
            window,
            cx,
        );
    }

    /// "Log out" from the rail: asked first, then that account leaves this
    /// computer (the open one as the account menu does it).
    fn confirm_logout(&mut self, info: SessionInfo, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        ui::confirm(
            tf("rail.logout_title", &[("server", &supervisor::server_label(&info))]),
            tf("rail.logout_body", &[("user", &info.username)]),
            t("rail.logout"),
            true,
            move |window, cx| app.update(cx, |app, cx| app.logout_account(info.clone(), window, cx)),
            window,
            cx,
        );
    }

    /// Signs an account out from the rail. The open one goes the way the
    /// account menu's sign-out does; another one is told to its server, then
    /// stops and leaves the keyring with its stored messages and files. A
    /// WhatsApp or Vibez refusal keeps it and says so. While it runs the
    /// account cannot be opened (`leaving`): its session goes at the end.
    fn logout_account(&mut self, info: SessionInfo, window: &mut Window, cx: &mut Context<Self>) {
        let key = supervisor::key(&info);
        if self.is_open(&key, cx) {
            return self.logout(window, cx);
        }
        server_rail::unmute(&info);
        self.apply_mutes(cx);
        if !self.leaving.insert(key.clone()) {
            return;
        }
        self.end_background_ring_of(&key, window, cx);
        let (accounts, target, running) = (self.accounts.clone(), info.clone(), key.clone());
        cx.work_in(window, forget_account(accounts, running, target), move |this, refused, window, cx| {
            this.leaving.remove(&key);
            if let Some(refused) = refused {
                return this.toast(t(refused), cx);
            }
            this.rail.update(cx, |rail, cx| rail.forget_unread(&key, cx));
            this.chat.update(cx, |chat, _| chat.forget_history(&key));
            crate::badge::set_account(&key, None, cx);
            crate::translation::forget(&info, cx);
            crate::reminders::forget(&info, cx);
            this.apply_mutes(cx);
            this.refresh_rail(window, cx);
        });
    }

    /// The account leaves the screen: it stays connected in the background,
    /// unless it is going for good (`delete_cache`: signed out, expired).
    fn stop_session(&mut self, delete_cache: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.notifier.clear(cx);
        if delete_cache && let Some(info) = self.open_account(cx) {
            let key = supervisor::key(&info);
            self.accounts.remove(&key);
            self.rail.update(cx, |rail, cx| rail.forget_unread(&key, cx));
            self.chat.update(cx, |chat, _| chat.forget_history(&key));
            crate::badge::set_account(&key, None, cx);
        }
        self.accounts.set_active(None);
        crate::badge::set_open(None, cx);
        let closing = self.chat.read(cx).chat.clone().filter(|_| delete_cache);
        if let Some(Chat::Native(session)) = &closing {
            session.shutdown();
            let _ = session.store.clear();
        }
        if let Some(forward) = self.forward.take() {
            forward.abort();
        }
        self.notifier.withdraw_call(cx);
        self.chat.update(cx, |chat, cx| {
            chat.end_call_ring(window, cx);
            if chat.chat.is_some() {
                chat.set_chat(None, window, cx);
            }
        });
        crate::media::clear(cx);
        crate::previews::clear();
        if let Some(Chat::Legacy(session)) = &closing {
            close_for_good(session);
        }
        if let Some(path) = self.db_path.take()
            && delete_cache
        {
            rv_core::store::Store::remove_files(&path);
        }
    }

    /// The next account signed in on this computer takes over, else the sign-in page.
    fn open_next(&mut self, next: Option<SessionInfo>, window: &mut Window, cx: &mut Context<Self>) {
        match next {
            Some(next) => self.switch_to(next, window, cx),
            None => {
                self.show_login(None, window, cx);
                self.refresh_rail(window, cx);
            }
        }
    }

    /// Signs this account out; another one signed in on this machine takes over.
    pub fn logout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_navigation(cx);
        self.navigation.link = None;
        let Some(chat) = self.chat.read(cx).chat.clone() else { return };
        let info = chat.info().clone();
        // A mute does not outlive the account: signing in again starts unmuted.
        server_rail::unmute(&info);
        self.apply_mutes(cx);
        match chat.clone() {
            // WhatsApp: the phone forgets this device first; a failure keeps the account.
            Chat::WhatsApp(session) => {
                if std::mem::replace(&mut self.unlinking, true) {
                    return;
                }
                cx.work_in(window, async move { session.unlink().await.is_ok() }, move |this, done, window, cx| {
                    this.unlinking = false;
                    if !this.chat.read(cx).shows(&chat) {
                        return;
                    }
                    if !done {
                        return this.toast(t("wa.logout_failed"), cx);
                    }
                    this.stop_session(true, window, cx);
                    cx.work_in(
                        window,
                        async move {
                            secrets::remove(&info).await;
                            secrets::forget_whatsapp(&info).await;
                            secrets::load_all().await.into_iter().next()
                        },
                        Self::open_next,
                    );
                });
            }
            Chat::Native(session) => {
                cx.work_in(window, async move { session.logout().await }, move |this, result, window, cx| {
                    if !this.chat.read(cx).shows(&chat) {
                        return;
                    }
                    if let Err(error) = result
                        && !matches!(error.code(), "session_rejected" | "server_identity_changed")
                    {
                        return this.chat.update(cx, |chat, cx| chat.native_error(&error, cx));
                    }
                    this.stop_session(true, window, cx);
                    crate::translation::forget(&info, cx);
                    crate::reminders::forget(&info, cx);
                    cx.work_in(
                        window,
                        async move {
                            secrets::remove(&info).await;
                            secrets::load_all().await.into_iter().next()
                        },
                        Self::open_next,
                    );
                });
            }
            Chat::Legacy(session) => {
                self.stop_session(true, window, cx);
                crate::translation::forget(&info, cx);
                crate::reminders::forget(&info, cx);
                cx.work_in(
                    window,
                    async move {
                        secrets::remove(&info).await;
                        if !session.logout().await {
                            secrets::keep_logout(&info).await;
                        }
                        secrets::load_all().await.into_iter().next()
                    },
                    Self::open_next,
                );
            }
        }
    }

    pub fn switch_to(&mut self, info: SessionInfo, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_navigation(cx);
        self.navigation.link = None;
        self.switch_to_for_link(info, window, cx);
    }

    pub(crate) fn switch_to_for_link(&mut self, info: SessionInfo, window: &mut Window, cx: &mut Context<Self>) {
        // Being signed out from the rail: opening it now would lose it under the user.
        if self.leaving.contains(&supervisor::key(&info)) {
            return;
        }
        secrets::set_active(&info);
        self.previous = None;
        self.start_session(info, window, cx);
    }

    /// The login page, with a way back to the account signed in now.
    pub fn add_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_navigation(cx);
        self.navigation.link = None;
        self.previous = self.open_account(cx);
        self.stop_session(false, window, cx);
        self.login.update(cx, |login, cx| login.empty(window, cx));
        self.show_login(None, window, cx);
    }

    fn cancel_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(previous) = self.previous.take() {
            self.start_session(previous, window, cx);
        }
    }

    /// The window closes: hidden, the app running on, or the end of it.
    /// True when it may close.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.login.update(cx, |login, cx| login.leave(window, cx));
        if crate::background::keep_running() && !crate::background::quitting() {
            crate::background::hide(window, cx);
            return false;
        }
        self.stop_session(false, window, cx);
        self.accounts.shutdown();
        true
    }
}

/// `logout_account`'s work for an account not open; the refusal to show when
/// its server said no and it stays.
async fn forget_account(accounts: Supervisor, key: String, info: SessionInfo) -> Option<&'static str> {
    match accounts.chat(&key) {
        Some(Chat::WhatsApp(session)) => {
            if session.unlink().await.is_err() {
                return Some("wa.logout_failed");
            }
            accounts.remove(&key);
            session.shutdown();
        }
        Some(Chat::Native(session)) => {
            if let Err(error) = session.logout().await
                && !matches!(error.code(), "session_rejected" | "server_identity_changed")
            {
                return Some("rail.logout_failed");
            }
            accounts.remove(&key);
            session.shutdown();
            let _ = session.store.clear();
        }
        Some(Chat::Legacy(session)) => {
            if !session.logout().await {
                secrets::keep_logout(&info).await;
            }
            accounts.remove(&key);
            close_for_good(&session);
            rv_core::store::Store::remove_files(&database_path(&info));
        }
        // Not running (expired, or never started): nothing to tell its
        // server now, but a Rocket.Chat or Mattermost token is revoked at
        // the next start (`keep_logout`), and its stored messages go.
        None if rv_core::whatsapp::is_whatsapp(&info) => {}
        None => {
            if info.native.is_none() {
                secrets::keep_logout(&info).await;
            }
            rv_core::store::Store::remove_files(&database_path(&info));
        }
    }
    secrets::remove(&info).await;
    if rv_core::whatsapp::is_whatsapp(&info) {
        secrets::forget_whatsapp(&info).await;
    }
    None
}

/// Tasks still running hold the store: release the file itself, or Windows
/// refuses its deletion and the messages stay on disk. The files the account
/// downloaded (decrypted ones included) go too.
fn close_for_good(session: &Arc<Session>) {
    session.shutdown();
    rv_desktop::media::clear_file_cache(session);
    session.store.close();
}

impl Render for AppWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = cx.weak_entity();
        let leave =
            move |window: &mut Window, cx: &mut App| app.update(cx, |app, cx| app.close(window, cx)).unwrap_or(true);
        let content = div()
            .id("app")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .bg(rgb(style::WINDOW))
            .sans()
            .text_color(rgb(style::TITLE))
            .child(zoomed_by_wheel())
            .map(|app| {
                #[cfg(target_os = "linux")]
                let app = app.child(crate::primary::follow(self.chat.clone()));
                app
            })
            .map(|app| match self.page {
                Page::Starting => {
                    app.items_center().justify_center().child(Spinner::new().color(rgb(style::PINK).into()))
                }
                Page::Login => app.child(div().flex_1().min_w_0().h_full().child(self.login.clone())),
                Page::Chat => {
                    app.child(self.rail.clone()).child(div().flex_1().min_w_0().h_full().child(self.chat.clone()))
                }
            })
            .child(self.popups.clone());
        titled(self.title(), leave, content, window)
    }
}

thread_local! {
    /// What a touchpad scrolled with Ctrl held, short of a zoom step.
    static SCROLLED: Cell<f32> = const { Cell::new(0.) };
}

/// How many zoom steps a touchpad's move makes after what was `pending`, and
/// what is left for the next one.
fn zoom_steps(pending: f32, moved: f32) -> (i32, f32) {
    const STEP: f32 = 40.;
    let pending = if pending * moved < 0. { moved } else { pending + moved };
    let steps = (pending / STEP).trunc();
    (steps as i32, pending - steps * STEP)
}

/// Ctrl and the wheel zoom, before a list under the pointer scrolls.
fn zoomed_by_wheel() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, (), window, _| {
            window.on_mouse_event(|event: &ScrollEvent, phase, window, cx| {
                if !phase.capture() || !event.modifiers.secondary(cx) || crate::viewer::focused(window) {
                    return;
                }
                let steps = match event.delta {
                    ScrollDelta::Pixels(moved) => {
                        let (steps, rest) = zoom_steps(SCROLLED.get(), moved.y.into());
                        SCROLLED.set(rest);
                        steps
                    }
                    ScrollDelta::Lines(turned) | ScrollDelta::Pages(turned) if turned.y == 0. => 0,
                    ScrollDelta::Lines(turned) | ScrollDelta::Pages(turned) => turned.y.signum() as i32,
                };
                for _ in 0..steps.abs() {
                    style::zoom(Some(steps > 0), cx);
                }
                cx.stop_propagation();
            });
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
mod tests {
    use super::zoom_steps;

    #[test]
    fn a_touchpad_zooms_by_whole_steps() {
        let (mut steps, mut pending) = (0, 0.);
        for _ in 0..10 {
            let (made, rest) = zoom_steps(pending, 10.);
            (steps, pending) = (steps + made, rest);
        }
        assert_eq!((steps, pending), (2, 20.));
        assert_eq!(zoom_steps(30., -45.), (-1, -5.));
        assert_eq!(zoom_steps(0., 0.), (0, 0.));
    }
}
