//! Against stand-ins for the notification server and the portal, on a session
//! bus of their own.

use core::prelude::v1::test;
use std::sync::Arc;

use zbus::fdo::RequestNameFlags;
use zbus::interface;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

use super::*;

/// What a stand-in heard; it answers a request once `go` lets it.
#[derive(Clone)]
struct Heard {
    calls: UnboundedSender<String>,
    go: Arc<tokio::sync::Semaphore>,
}

impl Heard {
    async fn call(&self, call: String) {
        let _ = self.calls.send(call);
        self.go.acquire().await.unwrap().forget();
    }
}

struct Server(Heard, u32);

#[interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<&'static str> {
        vec!["actions", "inline-reply"]
    }

    #[expect(clippy::too_many_arguments, reason = "the interface's own")]
    async fn notify(
        &mut self,
        _app: String,
        replaces: u32,
        _icon: String,
        title: String,
        _body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        timeout: i32,
    ) -> u32 {
        let actions: Vec<_> = actions.iter().step_by(2).map(String::as_str).collect();
        let transient = hints.get("transient").and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or_default();
        let urgency = hints.get("urgency").and_then(|v| v.downcast_ref::<u8>().ok()).unwrap_or(1);
        let policy = if actions.contains(&"accept") {
            format!(" {urgency} {transient} {timeout}")
        } else {
            assert!(!transient);
            assert_eq!(timeout, -1);
            String::new()
        };
        self.0.call(format!("notify {replaces} {title} {}{policy}", actions.join(","))).await;
        if replaces == 0 {
            self.1 += 1;
        }
        if replaces == 0 { self.1 } else { replaces }
    }

    fn close_notification(&self, id: u32) {
        let _ = self.0.calls.send(format!("close {id}"));
    }

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, action: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn notification_replied(emitter: &SignalEmitter<'_>, id: u32, text: &str) -> zbus::Result<()>;
}

struct Portal(Heard);

#[interface(name = "org.freedesktop.portal.Notification")]
impl Portal {
    async fn add_notification(&self, _key: String, card: HashMap<String, OwnedValue>) {
        let title = card["title"].downcast_ref::<String>().unwrap();
        self.0.call(format!("add {title}")).await;
    }

    async fn remove_notification(&self, _key: String) {
        self.0.call("remove".to_owned()).await;
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }

    #[zbus(property)]
    fn supported_options(&self) -> HashMap<String, OwnedValue> {
        let purposes = Value::from(vec!["im.reply-with-text"]).try_to_owned().unwrap();
        HashMap::from([("button-purpose".to_owned(), purposes)])
    }
}

struct Bench {
    calls: UnboundedReceiver<String>,
    go: Arc<tokio::sync::Semaphore>,
    orders: UnboundedSender<Order>,
    told: UnboundedReceiver<Told>,
    server: SignalEmitter<'static>,
}

impl Bench {
    async fn new() -> Self {
        let bus = Connection::session().await.unwrap();
        let (calls, heard) = unbounded_channel();
        let go = Arc::new(tokio::sync::Semaphore::new(0));
        let stand_in = Heard { calls, go: go.clone() };
        bus.object_server().at(PATH, Server(stand_in.clone(), 0)).await.unwrap();
        let portal = Portal(stand_in);
        bus.object_server().at("/org/freedesktop/portal/desktop", portal).await.unwrap();
        for name in [BUS, "org.freedesktop.portal.Desktop"] {
            // Refused where a real one runs: this bus is not ours.
            bus.request_name_with_flags(name, RequestNameFlags::DoNotQueue.into()).await.unwrap();
        }
        let (sender, told) = unbounded_channel();
        let orders = start(Connection::session().await.unwrap(), sender);
        Bench { calls: heard, go, orders, told, server: SignalEmitter::new(&bus, PATH).unwrap().into_owned() }
    }

    fn order(&self, order: Order) {
        self.orders.send(order).ok().unwrap();
    }

    fn show(&self, rid: &str, title: &str) {
        let (rid, id, title) = (rid.to_owned(), "m".to_owned(), title.to_owned());
        self.order(Order::Show { rid, id, title, body: String::new(), picture: None, loud: true });
    }

    async fn heard(&mut self) -> String {
        tokio::time::timeout(Duration::from_secs(5), self.calls.recv()).await.expect("a call").unwrap()
    }

    async fn silent(&mut self) {
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(self.calls.try_recv().ok(), None);
    }

    fn answer(&self) {
        self.go.add_permits(1);
    }

    async fn told(&mut self) -> Told {
        tokio::time::timeout(Duration::from_secs(5), self.told.recv()).await.expect("an event").unwrap()
    }
}

#[test]
#[ignore = "run explicitly on a disposable session bus by check-notification-activation.sh"]
fn notifications_follow_their_room_and_their_call() {
    rv_desktop::i18n::init();
    rv_desktop::runtime().block_on(async {
        let mut bench = Bench::new().await;
        rooms(&mut bench).await;
        calls(&mut bench).await;
        portal_cards(&mut bench).await;
    });
}

async fn rooms(bench: &mut Bench) {
    bench.show("room", "first");
    assert_eq!(bench.heard().await, "notify 0 first default,inline-reply,mark-read,:+1:,:heart:,:joy:");
    bench.show("room", "second");
    bench.show("room", "third");
    bench.silent().await;
    bench.answer();
    assert_eq!(bench.heard().await, "notify 1 third default,inline-reply,mark-read,:+1:,:heart:,:joy:");
    bench.answer();
    bench.silent().await;
    Server::notification_replied(&bench.server, 1, "Réponse").await.unwrap();
    let Told::Did(event) = bench.told().await else { panic!("not an event") };
    assert_eq!(event, Event::Reply { room: "room".into(), message: "m".into(), text: "Réponse".into() });
    Server::action_invoked(&bench.server, 1, ":heart:").await.unwrap();
    let Told::Did(event) = bench.told().await else { panic!("not an event") };
    assert_eq!(event, Event::React { room: "room".into(), message: "m".into(), shortcode: ":heart:".into() });
    Server::action_invoked(&bench.server, 1, "mark-read").await.unwrap();
    let Told::Did(event) = bench.told().await else { panic!("not an event") };
    assert_eq!(event, Event::MarkRead { room: "room".into(), message: "m".into() });
    bench.order(Order::Withdraw("room".into()));
    assert_eq!(bench.heard().await, "close 1");
}

async fn calls(bench: &mut Bench) {
    let ring = || Order::Call {
        rid: "room".into(),
        message: String::new(),
        caller: "Camille".into(),
        accept: Some("voice_session.accept"),
    };
    bench.order(ring());
    assert_eq!(bench.heard().await, "notify 0 Camille default,decline,accept 1 true 8000");
    bench.answer();
    bench.silent().await;
    Server::action_invoked(&bench.server, 2, "accept").await.unwrap();
    assert!(matches!(bench.told().await, Told::Call(true)));
    bench.order(Order::EndCall);
    assert_eq!(bench.heard().await, "close 2");
    // It stops ringing before the server has given the notification its number.
    bench.order(ring());
    bench.heard().await;
    bench.order(Order::EndCall);
    bench.silent().await;
    bench.answer();
    assert_eq!(bench.heard().await, "close 3");
}

async fn portal_cards(bench: &mut Bench) {
    let key = format!("rv-native:{}:room", "a".repeat(64));
    bench.show(&key, "first");
    assert_eq!(bench.heard().await, "add first");
    bench.show(&key, "second");
    bench.silent().await;
    bench.answer();
    assert_eq!(bench.heard().await, "add second");
    bench.order(Order::Withdraw(key));
    bench.silent().await;
    bench.answer();
    assert_eq!(bench.heard().await, "remove");
    bench.answer();
    bench.silent().await;
}
