//! `RV_SMOKE_CUSTOM_NOTIFICATIONS`: the cards' rules checked on real windows,
//! with the last card left up for `RV_SMOKE_DELAY_MS`, then the app ends.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use rv_core::notify::Incoming;
use rv_native::Event;

use super::{Card, Cards};
use crate::notifier::Pictures;
use crate::smoke::{check, delay};

struct Run {
    cards: Rc<Cards>,
    events: Rc<RefCell<Vec<Event>>>,
    quiet: Rc<Cell<bool>>,
}

fn sample(room: &str, id: &str) -> Incoming {
    Incoming {
        rid: room.to_owned(),
        id: id.to_owned(),
        author: "Camille".to_owned(),
        room_name: "design".to_owned(),
        body: Some("The new RocketVibe cards are ready ✨".to_owned()),
        ..Default::default()
    }
}

pub fn start(cx: &mut App) -> bool {
    if std::env::var_os("RV_SMOKE_CUSTOM_NOTIFICATIONS").is_none() {
        return false;
    }
    let (events, quiet) = (Rc::new(RefCell::new(Vec::new())), Rc::new(Cell::new(false)));
    let (sent, held) = (events.clone(), quiet.clone());
    let cards = Cards::new(Rc::new(move |event, _| sent.borrow_mut().push(event)), Rc::new(move || held.get()));
    cx.spawn(async move |cx| {
        Run { cards, events, quiet }.all(cx).await;
        cx.update(|cx| cx.quit());
    })
    .detach();
    true
}

async fn wait(cx: &AsyncApp, milliseconds: u64) {
    cx.background_executor().timer(Duration::from_millis(milliseconds)).await;
}

impl Run {
    async fn show(&self, incoming: Incoming, pictures: Pictures, cx: &mut AsyncApp) {
        let shown = |cx: &App| {
            let open = self.cards.open.borrow();
            open.iter().any(|open| {
                let card = &open.card.read(cx).incoming;
                card.rid == incoming.rid && card.id == incoming.id
            })
        };
        cx.update(|cx| {
            self.cards.show(&incoming, &pictures, |_| check("a card can be shown", false, "the fallback ran"), cx);
        });
        for _ in 0..50 {
            wait(cx, 40).await;
            if cx.update(|cx| shown(cx)) {
                return wait(cx, 60).await;
            }
        }
        check("card shown", false, &incoming.rid);
    }

    fn rooms(&self, cx: &mut AsyncApp) -> Vec<String> {
        cx.update(|cx| self.cards.open.borrow().iter().map(|open| open.card.read(cx).incoming.rid.clone()).collect())
    }

    /// Acts on the card of `room`, in its window.
    fn on(
        &self,
        room: &str,
        cx: &mut AsyncApp,
        act: impl FnOnce(&mut Card, &mut Window, &mut Context<Card>) + 'static,
    ) {
        cx.update(|cx| {
            let Some(open) = self.cards.room(room, cx) else { return check("card found", false, room) };
            let _ = open.window.update(cx, |_, window, cx| open.card.update(cx, |card, cx| act(card, window, cx)));
        });
    }

    fn last(&self) -> Option<Event> {
        self.events.borrow().last().cloned()
    }

    async fn all(&self, cx: &mut AsyncApp) {
        #[cfg(windows)]
        let foreground = rv_native::notification_foreground();
        for room in ["a", "b", "c", "d"] {
            self.show(sample(room, "m1"), Pictures::default(), cx).await;
        }
        #[cfg(windows)]
        check("cards do not steal focus", rv_native::notification_foreground() == foreground, foreground);
        let rooms = self.rooms(cx);
        check("bounded stack evicts oldest room", rooms == ["b", "c", "d"], &rooms);
        self.replies(cx).await;
        self.actions(cx).await;
        self.lifetimes(cx).await;
        self.preview(cx).await;
        if !crate::smoke::failed() {
            println!("custom notifications: all checks passed");
        }
    }

    async fn replies(&self, cx: &mut AsyncApp) {
        self.on("d", cx, |card, window, cx| {
            card.edit(window, cx);
            card.reply.update(cx, |reply, cx| reply.set_value("A draft worth keeping", window, cx));
        });
        self.show(sample("d", "m2"), Pictures::default(), cx).await;
        self.on("d", cx, |card, window, cx| {
            let kept = card.reply.read(cx).value();
            check("replacement keeps draft", card.editing && kept == "A draft worth keeping", &kept);
            card.reply.update(cx, |reply, cx| reply.set_value("  ", window, cx));
            card.send(cx);
        });
        wait(cx, 100).await;
        check("blank reply not sent", self.events.borrow().is_empty(), self.last());
        self.on("d", cx, |card, window, cx| {
            card.reply.update(cx, |reply, cx| reply.set_value("Looks great!", window, cx));
            card.send(cx);
        });
        wait(cx, 100).await;
        let reply = Event::Reply { room: "d".into(), message: "m2".into(), text: "Looks great!".into() };
        check("reply targets latest message once", *self.events.borrow() == [reply], self.last());
        let rooms = self.rooms(cx);
        check("reply dismisses card", rooms == ["b", "c"], &rooms);
    }

    async fn actions(&self, cx: &mut AsyncApp) {
        self.on("b", cx, |card, _, cx| card.react(":+1:", cx));
        wait(cx, 100).await;
        let react = Event::React { room: "b".into(), message: "m1".into(), shortcode: ":+1:".into() };
        check("reaction routing", self.last() == Some(react), self.last());
        self.on("c", cx, |card, _, cx| card.read(cx));
        wait(cx, 100).await;
        let read = Event::MarkRead { room: "c".into(), message: "m1".into() };
        check("mark read routing", self.last() == Some(read), self.last());
        self.show(sample("open", "m3"), Pictures::default(), cx).await;
        self.on("open", cx, |card, _, cx| card.open(cx));
        wait(cx, 100).await;
        let open = Event::Open { room: "open".into(), message: "m3".into() };
        check("open routing", self.last() == Some(open), self.last());
        self.show(Incoming { body: None, ..sample("secret", "m4") }, Pictures::default(), cx).await;
        self.on("secret", cx, |card, _, _| {
            check("encrypted card hides reply and reactions", !card.answerable(), "");
        });
        cx.update(|cx| self.cards.withdraw("secret", cx));
        let rooms = self.rooms(cx);
        check("read removes room card", rooms.is_empty(), &rooms);
    }

    async fn lifetimes(&self, cx: &mut AsyncApp) {
        for room in ["expire", "hover"] {
            self.show(sample(room, "m5"), Pictures::default(), cx).await;
        }
        // Set for both: the real pointer may rest where the cards open.
        for (room, hover) in [("expire", false), ("hover", true)] {
            self.on(room, cx, move |card, _, _| {
                card.hover = hover;
                card.deadline = Instant::now();
            });
        }
        wait(cx, 500).await;
        let rooms = self.rooms(cx);
        check("timeout respects hover", rooms == ["hover"], &rooms);
        cx.update(|cx| self.cards.clear(cx));
        let rooms = self.rooms(cx);
        check("account switch clears cards", rooms.is_empty(), &rooms);
        self.show(sample("quiet", "mq"), Pictures::default(), cx).await;
        self.quiet.set(true);
        wait(cx, 500).await;
        let rooms = self.rooms(cx);
        check("quiet state dismisses visible cards", rooms.is_empty(), &rooms);
        self.quiet.set(false);
    }

    async fn preview(&self, cx: &mut AsyncApp) {
        let file = |path: &str| {
            let path = std::env::current_dir().ok()?.join(path);
            url::Url::from_file_path(path).ok().map(String::from)
        };
        let pictures = Pictures {
            avatar: file("data/icons/hicolor/64x64/apps/com.rocketvibe.app.png"),
            image: file("data/windows/installer/wizard-202x386.png"),
        };
        let incoming = Incoming {
            direct: true,
            body: Some("Hey! These notifications feel like RocketVibe now ✨".to_owned()),
            ..sample("preview", "m7")
        };
        self.show(incoming, pictures, cx).await;
        self.on("preview", cx, |card, window, _| {
            card.hover = true;
            let width = window.viewport_size().width;
            check("image preview stays within card width", width <= px(400.), width);
        });
        wait(cx, delay(500)).await;
        cx.update(|cx| self.cards.clear(cx));
    }
}
