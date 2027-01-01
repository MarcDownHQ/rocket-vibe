//! Desktop notifications: the session bus on Linux, the system's own through
//! rv-native on Windows and macOS, or RocketVibe's cards on Windows.

mod cards;
#[cfg(target_os = "linux")]
mod desktop;
pub mod pictures;
#[cfg(target_os = "linux")]
mod portal;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Instant;

use gpui_kit::{App, Global};
use rv_core::notify::{Bursts, Incoming};
use rv_core::reminders::{self, Fired};
use rv_desktop::i18n::t;
pub use rv_desktop::notifications::*;
use rv_desktop::sounds::{self, Sound};
use rv_native::Event;
use tokio::sync::mpsc::unbounded_channel;

use crate::window;
use cards::Cards;
#[cfg(target_os = "linux")]
use desktop::Order;

/// What the user did with a notification.
enum Told {
    Did(Event),
    /// The ringing call's Accept (true) or Decline.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Call(bool),
}

type OnCall = Rc<dyn Fn(bool, &mut App)>;

pub struct Notifier {
    cards: Rc<Cards>,
    /// The rooms whose notification may be on screen.
    pub(crate) rooms: rv_desktop::notifications::RoomNotices,
    bursts: RefCell<Bursts>,
    #[cfg(target_os = "linux")]
    desktop: Option<tokio::sync::mpsc::UnboundedSender<Order>>,
    /// The room of the ringing call's notification.
    call: RefCell<Option<String>>,
    on_call: RefCell<Option<OnCall>>,
}

#[derive(Default)]
struct Current(Weak<Notifier>);

impl Global for Current {}

/// The window's notifier, for the settings' test and diagnostics.
pub fn current(cx: &App) -> Option<Rc<Notifier>> {
    cx.try_global::<Current>()?.0.upgrade()
}

/// Lets the `RV_SMOKE_CUSTOM_NOTIFICATIONS` run show the cards, without a window.
pub fn cards_smoke(cx: &mut App) -> bool {
    cards::smoke::start(cx)
}

fn did(event: Event, cx: &mut App) {
    window::with(cx, |app, window, cx| app.notification_event(event, window, cx));
}

impl Notifier {
    pub fn new(cx: &mut App) -> Rc<Self> {
        let (told, mut heard) = unbounded_channel();
        #[cfg(target_os = "linux")]
        let desktop = crate::instance::bus::connection().map(|bus| desktop::start(bus, told));
        #[cfg(not(target_os = "linux"))]
        rv_native::init(
            rv_desktop::APP_ID,
            "RocketVibe",
            Box::new(move |event| {
                let _ = told.send(Told::Did(event));
            }),
        );
        let this = Rc::new(Notifier {
            cards: Cards::new(Rc::new(did), Rc::new(rv_native::quiet)),
            rooms: Default::default(),
            bursts: RefCell::default(),
            #[cfg(target_os = "linux")]
            desktop,
            call: RefCell::default(),
            on_call: RefCell::default(),
        });
        cx.set_global(Current(Rc::downgrade(&this)));
        cx.spawn(async move |cx| {
            while let Some(told) = heard.recv().await {
                cx.update(|cx| match told {
                    Told::Did(event) => did(event, cx),
                    Told::Call(accept) => {
                        let handler = current(cx).and_then(|this| this.on_call.borrow().clone());
                        if let Some(handler) = handler {
                            handler(accept, cx);
                        }
                    }
                });
            }
        })
        .detach();
        this
    }

    #[cfg(target_os = "linux")]
    fn order(&self, order: Order) {
        if let Some(desktop) = &self.desktop {
            let _ = desktop.send(order);
        }
    }

    pub fn show(self: &Rc<Self>, incoming: &Incoming, pictures: &Pictures, cx: &mut App) {
        self.rooms.begin(&incoming.rid);
        let loud = self.bursts.borrow_mut().loud(&incoming.rid, Instant::now());
        if !custom_enabled() {
            return self.show_system(incoming, pictures, loud);
        }
        // Respect both the system's quiet mode and the app's notifications turned off.
        if rv_native::quiet() {
            return;
        }
        let played = Rc::new(Cell::new(false));
        let (weak, shown, files, silent) = (Rc::downgrade(self), incoming.clone(), pictures.clone(), played.clone());
        let fallback = move |_: &mut App| {
            if let Some(this) = weak.upgrade() {
                this.show_system(&shown, &files, loud && !silent.get());
            }
        };
        self.cards.show(incoming, pictures, fallback, cx);
        if own_sound() && loud {
            played.set(true);
            sounds::play(Sound::Message);
        }
    }

    /// The system's own notification. On Windows: the conversation as its
    /// header, the author's round photo, the picture, quick buttons, and the
    /// app's own sound in place of the system's.
    fn show_system(&self, incoming: &Incoming, pictures: &Pictures, loud: bool) {
        let summary = if incoming.direct {
            incoming.author.clone()
        } else {
            format!("{} · #{}", incoming.author, incoming.room_name)
        };
        let body = incoming.body.clone().unwrap_or_else(|| t("message.encrypted").to_owned());
        #[cfg(target_os = "linux")]
        self.order(Order::Show {
            rid: incoming.rid.clone(),
            id: incoming.id.clone(),
            title: summary,
            body,
            picture: pictures.preview().cloned(),
            loud,
        });
        #[cfg(not(target_os = "linux"))]
        {
            let link = rv_core::native::notifications::notification_url(&incoming.rid, &incoming.id);
            let in_room = !incoming.rid.is_empty();
            let header = (cfg!(windows) && in_room)
                .then(|| if incoming.direct { incoming.author.clone() } else { format!("#{}", incoming.room_name) });
            // Under a header naming the room, the author alone says who wrote.
            let title = if header.is_some() { incoming.author.as_str() } else { summary.as_str() };
            // Vibez accounts route their actions by notification key: open and reply only.
            let quick = (in_room && link.is_none()).then(|| rv_native::QuickActions {
                reactions: &rv_native::QUICK_REACTIONS,
                mark_read: t("notify.mark_read"),
            });
            rv_native::show(&rv_native::Toast {
                room: &incoming.rid,
                message: &incoming.id,
                title,
                body: &body,
                activation_link: link.as_deref(),
                reply: Some(rv_native::ReplyLabels {
                    placeholder: t("notify.reply_placeholder"),
                    send: t("notify.reply"),
                }),
                header: header.as_deref(),
                avatar: pictures.avatar.as_deref(),
                image: pictures.image.as_deref(),
                quick,
                silent: own_sound() || !loud,
            });
            if own_sound() && loud && !rv_native::quiet() {
                sounds::play(Sound::Message);
            }
        }
    }

    /// A notification of no room, to see whether the system shows ours.
    pub fn test(self: &Rc<Self>, cx: &mut App) {
        let incoming = Incoming {
            author: "RocketVibe".to_owned(),
            direct: true,
            body: Some(t("notify.test_body").to_owned()),
            ..Default::default()
        };
        self.show(&incoming, &Pictures::default(), cx);
    }

    /// A reminder whose time came: "Reminder", the room, "<author>: <excerpt>".
    /// Its key (`rv_core::reminders::NOTIFICATION_PREFIX`) and its link travel
    /// as the room and the message of any other notification, so a click
    /// follows the link to the account, the room and the message.
    pub fn remind(&self, fired: &Fired, _: &mut App) {
        let title = reminders::title();
        let body = format!("{}\n{}", fired.reminder.room_name, fired.reminder.line());
        let link = fired.link.clone().unwrap_or_default();
        #[cfg(target_os = "linux")]
        self.order(Order::Remind { key: fired.key.clone(), link, title: title.to_owned(), body });
        #[cfg(not(target_os = "linux"))]
        {
            rv_native::show(&rv_native::Toast {
                room: &fired.key,
                message: &link,
                title,
                body: &body,
                // A protocol activation reaches the running app as a link.
                activation_link: (cfg!(windows) && !link.is_empty()).then_some(link.as_str()),
                silent: own_sound(),
                ..Default::default()
            });
            if own_sound() && !rv_native::quiet() {
                sounds::play(Sound::Message);
            }
        }
    }

    /// What shows our notifications, in words.
    pub fn describe(&self, done: impl FnOnce(String, &mut App) + 'static, cx: &mut App) {
        if custom_enabled() {
            return done(t("notify.backend_custom").to_owned(), cx);
        }
        #[cfg(target_os = "linux")]
        {
            let (answer, heard) = tokio::sync::oneshot::channel();
            self.order(Order::Describe(answer));
            cx.spawn(async move |cx| {
                let text = heard.await.unwrap_or_else(|_| t("notify.backend_none").to_owned());
                cx.update(|cx| done(text, cx));
            })
            .detach();
        }
        #[cfg(not(target_os = "linux"))]
        done(t(if cfg!(windows) { "notify.backend_windows" } else { "notify.backend_macos" }).to_owned(), cx);
    }

    /// What the call notification's Accept (true) and Decline (false) do.
    pub fn set_call_handler(&self, handler: impl Fn(bool, &mut App) + 'static) {
        self.on_call.replace(Some(Rc::new(handler)));
    }

    /// A call ringing in the room `rid`: Accept and Decline where the server
    /// takes actions, else a click opens the room. `message` is the one that
    /// announced it, if any.
    pub fn show_call(&self, rid: &str, message: &str, caller: &str, decline_only: bool, _: &mut App) {
        self.call.replace(Some(rid.to_owned()));
        #[cfg(target_os = "linux")]
        self.order(Order::Call {
            rid: rid.to_owned(),
            message: message.to_owned(),
            caller: caller.to_owned(),
            decline_only,
        });
        #[cfg(not(target_os = "linux"))]
        rv_native::show(&rv_native::Toast {
            room: rid,
            message,
            title: caller,
            body: t(if decline_only { "call.decline_only" } else { "voice_session.incoming" }),
            ..Default::default()
        });
    }

    /// The call stopped ringing: its notification goes.
    pub fn withdraw_call(&self, _: &mut App) {
        let Some(room) = self.call.take() else { return };
        #[cfg(target_os = "linux")]
        {
            let _ = room;
            self.order(Order::EndCall);
        }
        #[cfg(not(target_os = "linux"))]
        rv_native::withdraw(&room);
    }

    /// Opening a room clears what it had on screen.
    pub fn withdraw(&self, rid: &str, cx: &mut App) {
        self.cards.withdraw(rid, cx);
        self.rooms.withdraw(rid);
        #[cfg(target_os = "linux")]
        self.order(Order::Withdraw(rid.to_owned()));
        #[cfg(not(target_os = "linux"))]
        if self.call.borrow().as_deref() != Some(rid) {
            rv_native::withdraw(rid);
        }
    }

    /// The account changes: its notifications and their actions go.
    pub fn clear(&self, cx: &mut App) {
        self.cards.clear(cx);
        for room in self.rooms.take() {
            self.withdraw(&room, cx);
        }
    }

    /// The app's own cards rather than the system's. Saved first: a refusal
    /// leaves the current ones in use.
    pub fn set_custom(&self, enabled: bool, cx: &mut App) -> std::io::Result<()> {
        rv_desktop::notifications::set_custom(enabled)?;
        self.clear(cx);
        Ok(())
    }
}
