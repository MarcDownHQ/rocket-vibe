//! Notifications on Linux, through `org.freedesktop.Notifications`: a click
//! opens the room, and where the server offers `inline-reply` (KDE Plasma)
//! the answer typed in the notification is sent to the room. One task owns
//! what is on screen; it takes orders and tells what the user did.

use std::collections::HashMap;
use std::future::{Future, pending};
use std::time::Duration;

use rv_core::notify::{Next, Replacements};
use rv_desktop::APP_ID;
use rv_desktop::i18n::{t, tf};
use rv_native::{Event, xml_escape};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use zbus::export::ordered_stream::OrderedStreamExt;
use zbus::proxy::SignalStream;
use zbus::zvariant::Value;
use zbus::{Connection, Message, Proxy, fdo};

use super::Told;
use super::portal::{self, Card, Latest, Shell};

const BUS: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

pub enum Order {
    Show { rid: String, id: String, title: String, body: String, picture: Option<String>, loud: bool },
    Remind { key: String, link: String, title: String, body: String },
    Call { rid: String, message: String, caller: String, accept: Option<&'static str> },
    EndCall,
    Withdraw(String),
    Describe(oneshot::Sender<String>),
}

/// One `Notify` request, but for the id it replaces.
struct Notice {
    /// What the notification stands for: its room's key and its message.
    target: (String, String),
    title: String,
    body: String,
    actions: Vec<&'static str>,
    hints: HashMap<&'static str, Value<'static>>,
    timeout: i32,
}

/// The answers to the requests sent.
enum Done {
    Room(String, String, Option<u32>),
    Reminder((String, String), Option<u32>),
    /// The ring it was for, by its number.
    Call(u64, (String, String), Option<u32>),
    Keyed(String, Option<Card>),
}

/// The call that rings: its number, and its notification once the server
/// gave it an id.
#[derive(Default)]
struct Ring {
    number: u64,
    ringing: bool,
    id: Option<u32>,
}

pub fn start(bus: Connection, told: UnboundedSender<Told>) -> UnboundedSender<Order> {
    let (orders, taken) = unbounded_channel();
    crate::ui::fire(async move {
        let (done, answers) = unbounded_channel();
        let (inline_reply, portal_reply, gnome) =
            tokio::join!(inline_reply(&bus), soon(portal::supports_reply(&bus)), soon(has_gnome(&bus)));
        let shell = match (portal_reply, inline_reply, gnome) {
            (Some(true), _, _) => Some(Shell::Portal),
            (_, false, Some(true)) => Some(Shell::Gnome),
            _ => None,
        };
        let service = Service {
            bus,
            told,
            done,
            inline_reply,
            shell,
            shown: HashMap::new(),
            rooms: Replacements::default(),
            ring: Ring::default(),
            keyed: Latest::new(),
        };
        service.run(taken, answers).await;
    });
    orders
}

/// The answer of a service, unless it takes more than two seconds.
async fn soon<T>(answer: impl Future<Output = T>) -> Option<T> {
    tokio::time::timeout(Duration::from_secs(2), answer).await.ok()
}

async fn inline_reply(bus: &Connection) -> bool {
    let answer = soon(bus.call_method(Some(BUS), PATH, Some(BUS), "GetCapabilities", &())).await;
    answer
        .and_then(Result::ok)
        .and_then(|answer| answer.body().deserialize::<Vec<String>>().ok())
        .is_some_and(|capabilities| capabilities.iter().any(|c| c == "inline-reply"))
}

async fn has_gnome(bus: &Connection) -> bool {
    let Ok(proxy) = fdo::DBusProxy::new(bus).await else { return false };
    match portal::GNOME.try_into() {
        Ok(name) => proxy.name_has_owner(name).await.unwrap_or(false),
        Err(_) => false,
    }
}

async fn notify(bus: &Connection, replaces: u32, notice: Notice) -> Option<u32> {
    let Notice { title, body, actions, hints, timeout, .. } = notice;
    let parameters = ("RocketVibe", replaces, "", title, xml_escape(&body), actions, hints, timeout);
    let answer = bus.call_method(Some(BUS), PATH, Some(BUS), "Notify", &parameters);
    let answer = tokio::time::timeout(Duration::from_secs(5), answer).await.ok()?.ok()?;
    answer.body().deserialize().ok()
}

async fn next(signals: &mut Option<SignalStream<'static>>) -> Option<Message> {
    match signals {
        Some(signals) => signals.next().await,
        None => pending().await,
    }
}

struct Service {
    bus: Connection,
    told: UnboundedSender<Told>,
    done: UnboundedSender<Done>,
    inline_reply: bool,
    /// Who shows Vibez messages: their actions must outlive the app, so a
    /// shell that keeps them comes before a notification without a field.
    shell: Option<Shell>,
    /// What each notification on screen stands for.
    shown: HashMap<u32, (String, String)>,
    /// Each room's notification on screen, replaced by the next one.
    rooms: Replacements<Notice>,
    ring: Ring,
    keyed: Latest<Card>,
}

impl Service {
    async fn run(mut self, mut orders: UnboundedReceiver<Order>, mut answers: UnboundedReceiver<Done>) {
        let mut signals = match Proxy::new(&self.bus, BUS, PATH, BUS).await {
            Ok(proxy) => proxy.receive_all_signals().await.ok(),
            Err(_) => None,
        };
        loop {
            tokio::select! {
                order = orders.recv() => match order {
                    Some(order) => self.order(order),
                    None => return,
                },
                Some(done) = answers.recv() => self.done(done),
                signal = next(&mut signals) => match signal {
                    Some(signal) => self.signal(&signal),
                    None => signals = None,
                },
            }
        }
    }

    fn order(&mut self, order: Order) {
        match order {
            Order::Show { rid, id, title, body, .. } if rid.starts_with("rv-native:") && self.shell.is_some() => {
                self.keyed(rid.clone(), Some(Card { key: rid, message: id, title, body }));
            }
            Order::Show { rid, id, title, body, picture, loud } => {
                let mut actions = vec!["default", t("notify.open")];
                let mut hints = hints();
                hints.insert("category", "im.received".into());
                if let Some(path) = picture {
                    hints.insert("image-path", path.into());
                }
                if !loud {
                    hints.insert("suppress-sound", true.into());
                }
                // No field in the notification (GNOME): the button opens the message.
                actions.push(if self.inline_reply { "inline-reply" } else { "reply" });
                actions.push(t("notify.reply"));
                actions.extend(rv_native::message_actions(&rid, &id, t("notify.mark_read")));
                if self.inline_reply {
                    hints.insert("x-kde-reply-placeholder-text", t("notify.reply_placeholder").into());
                }
                let notice = Notice { target: (rid.clone(), id), title, body, actions, hints, timeout: -1 };
                if let Some((replaces, notice)) = self.rooms.submit(&rid, notice) {
                    self.show(rid, replaces, notice);
                }
            }
            Order::Remind { key, link, title, body } => {
                let mut hints = hints();
                hints.insert("category", "im.received".into());
                let (target, actions) = ((key, link), vec!["default", t("notify.open")]);
                let notice = Notice { target: target.clone(), title, body, actions, hints, timeout: -1 };
                self.spawn(notice, 0, move |id| Done::Reminder(target, id));
            }
            Order::Call { rid, message, caller, accept } => {
                self.end_call();
                self.ring = Ring { number: self.ring.number + 1, ringing: true, id: None };
                let number = self.ring.number;
                let mut hints = hints();
                hints.insert("urgency", 1u8.into());
                hints.insert("transient", true.into());
                let target = (rid, message);
                let notice = Notice {
                    target: target.clone(),
                    title: caller,
                    body: t(if accept.is_none() { "call.decline_only" } else { "voice_session.incoming" }).to_owned(),
                    actions: {
                        let mut actions = vec!["default", t("notify.open"), "decline", t("voice_session.decline")];
                        if let Some(label) = accept {
                            actions.extend(["accept", t(label)]);
                        }
                        actions
                    },
                    hints,
                    timeout: 8_000,
                };
                self.spawn(notice, 0, move |id| Done::Call(number, target, id));
            }
            Order::EndCall => self.end_call(),
            Order::Withdraw(rid) => {
                if rid.starts_with("rv-native:") && self.shell.is_some() {
                    self.keyed(rid.clone(), None);
                }
                if let Some(id) = self.rooms.withdraw(&rid) {
                    self.close(id);
                }
            }
            Order::Describe(answer) => {
                let (bus, inline, portal) = (self.bus.clone(), self.inline_reply, self.shell == Some(Shell::Portal));
                tokio::spawn(async move {
                    let _ = answer.send(describe(&bus, inline, portal).await);
                });
            }
        }
    }

    fn done(&mut self, done: Done) {
        match done {
            Done::Room(rid, message, id) => {
                if let Some(id) = id {
                    self.shown.insert(id, (rid.clone(), message));
                }
                match self.rooms.sent(&rid, id) {
                    Next::Idle => {}
                    Next::Send(replaces, notice) => self.show(rid, replaces, notice),
                    Next::Close(id) => self.close(id),
                }
            }
            Done::Reminder(target, Some(id)) => {
                self.shown.insert(id, target);
            }
            Done::Call(number, target, Some(id)) => {
                if self.ring.ringing && self.ring.number == number {
                    self.ring.id = Some(id);
                    self.shown.insert(id, target);
                } else {
                    // It stopped ringing before the server answered.
                    self.close(id);
                }
            }
            Done::Reminder(_, None) | Done::Call(_, _, None) => {}
            Done::Keyed(key, card) => {
                if let Some(next) = self.keyed.sent(&key, &card) {
                    self.send_keyed(key, next);
                }
            }
        }
    }

    fn signal(&mut self, signal: &Message) {
        let header = signal.header();
        let Some(member) = header.member() else { return };
        let body = signal.body();
        match member.as_str() {
            "ActionInvoked" => {
                let Ok((id, action)) = body.deserialize::<(u32, String)>() else { return };
                if self.ring.id == Some(id) && (action == "accept" || action == "decline") {
                    let _ = self.told.send(Told::Call(action == "accept"));
                } else if let Some((room, message)) = self.shown.get(&id).cloned() {
                    if action == "default" || action == "reply" {
                        let _ = self.told.send(Told::Did(Event::Open { room, message }));
                    } else if self.rooms.is_current(&room, id)
                        && let Some(event) = rv_native::message_action(room, message, &action)
                    {
                        let _ = self.told.send(Told::Did(event));
                    }
                }
            }
            "NotificationReplied" => {
                let Ok((id, text)) = body.deserialize::<(u32, String)>() else { return };
                if let Some((room, message)) = self.shown.get(&id).cloned() {
                    let _ = self.told.send(Told::Did(Event::Reply { room, message, text }));
                }
            }
            "NotificationClosed" => {
                let Ok((id, _)) = body.deserialize::<(u32, u32)>() else { return };
                if self.ring.id == Some(id) {
                    self.ring.id = None;
                }
                if let Some((room, _)) = self.shown.remove(&id) {
                    self.rooms.closed(&room, id);
                }
            }
            _ => {}
        }
    }

    /// Sends a room's notification; the one that comes meanwhile takes its place.
    fn show(&self, rid: String, replaces: u32, notice: Notice) {
        let message = notice.target.1.clone();
        self.spawn(notice, replaces, move |id| Done::Room(rid, message, id));
    }

    fn spawn(&self, notice: Notice, replaces: u32, answer: impl FnOnce(Option<u32>) -> Done + Send + 'static) {
        let (bus, done) = (self.bus.clone(), self.done.clone());
        tokio::spawn(async move {
            let id = notify(&bus, replaces, notice).await;
            let _ = done.send(answer(id));
        });
    }

    fn end_call(&mut self) {
        self.ring.ringing = false;
        if let Some(id) = self.ring.id.take() {
            self.close(id);
        }
    }

    fn close(&mut self, id: u32) {
        self.shown.remove(&id);
        let bus = self.bus.clone();
        tokio::spawn(async move {
            let _ = soon(bus.call_method(Some(BUS), PATH, Some(BUS), "CloseNotification", &id)).await;
        });
    }

    fn keyed(&mut self, key: String, card: Option<Card>) {
        if let Some(next) = self.keyed.want(&key, card) {
            self.send_keyed(key, next);
        }
    }

    fn send_keyed(&self, key: String, card: Option<Card>) {
        let Some(shell) = self.shell else { return };
        let (bus, done) = (self.bus.clone(), self.done.clone());
        tokio::spawn(async move {
            let sent = portal::send(&bus, shell, &key, card.as_ref());
            let _ = tokio::time::timeout(Duration::from_secs(5), sent).await;
            let _ = done.send(Done::Keyed(key, card));
        });
    }
}

fn hints() -> HashMap<&'static str, Value<'static>> {
    HashMap::from([("desktop-entry", APP_ID.into())])
}

async fn describe(bus: &Connection, inline_reply: bool, portal: bool) -> String {
    if portal {
        let (name, reply) = ("XDG Desktop Portal", t("notify.reply_yes"));
        return tf("notify.backend_server", &[("name", name), ("version", "2"), ("reply", reply)]);
    }
    let answer = soon(bus.call_method(Some(BUS), PATH, Some(BUS), "GetServerInformation", &())).await;
    let server = answer
        .and_then(Result::ok)
        .and_then(|answer| answer.body().deserialize::<(String, String, String, String)>().ok());
    match server {
        Some((name, _, version, _)) => {
            let reply = t(if inline_reply { "notify.reply_yes" } else { "notify.reply_no" });
            tf("notify.backend_server", &[("name", &name), ("version", &version), ("reply", reply)])
        }
        None => t("notify.backend_none").to_owned(),
    }
}

#[cfg(test)]
mod tests;
