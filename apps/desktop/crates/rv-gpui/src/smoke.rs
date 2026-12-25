//! Checks run from the environment, as the GTK app's: they say what they
//! find on standard output and make the app fail.
//!
//!   RV_SMOKE_AUTOSTART=on|off   sets starting at login, says what the system
//!                               has, and ends
//!   RV_SMOKE_SIZE=<w>x<h>       the window's size
//!   RV_SMOKE_LOGIN=<server>|<user>|<password>  signs in
//!   RV_SMOKE_ROOM=<name>        opens that room, then RV_SMOKE_SEND=<text>
//!   RV_SMOKE_UPDATE=1|install   the update card is there; installs it
//!   RV_SMOKE_EXPECT=<a>|<b>     each is in one message on screen, and
//!   RV_SMOKE_EXPECT_ABSENT=…    in none, after RV_SMOKE_DELAY_MS (8000); the
//!                               app then ends
//!   RV_SMOKE_CUSTOM_NOTIFICATIONS=1  the notification cards alone
//!   RV_SMOKE_GALLERY=1          sample messages, no server: see `gallery`

pub mod gallery;

use std::fmt::Debug;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::*;
use rv_desktop::i18n::t;

use crate::updater;
use crate::window::{AppWindow, Page};

static FAILED: AtomicBool = AtomicBool::new(false);

pub fn failed() -> bool {
    FAILED.load(Ordering::SeqCst)
}

pub fn check(label: &str, okay: bool, detail: impl Debug) {
    println!("smoke: {label}: {}", if okay { "ok".to_owned() } else { format!("FAILED ({detail:?})") });
    if !okay {
        FAILED.store(true, Ordering::SeqCst);
    }
}

fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn list(name: &str) -> Vec<String> {
    variable(name).map(|all| all.split('|').map(str::to_owned).collect()).unwrap_or_default()
}

pub fn delay(usual: u64) -> u64 {
    variable("RV_SMOKE_DELAY_MS").and_then(|delay| delay.parse().ok()).unwrap_or(usual)
}

pub fn autostart() -> Option<ExitCode> {
    let wanted = match variable("RV_SMOKE_AUTOSTART")?.as_str() {
        "on" => true,
        "off" => false,
        _ => return None,
    };
    let set = rv_native::set_autostart(wanted);
    let now = rv_native::autostart();
    println!("smoke: autostart supported {} set {set:?} now {now}", rv_native::autostart_supported());
    Some(if set.is_ok() && now == wanted { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

pub fn size() -> Option<Size<Pixels>> {
    let size = variable("RV_SMOKE_SIZE")?;
    let (width, height) = size.split_once('x')?;
    Some(gpui_kit::size(px(width.parse().ok()?), px(height.parse().ok()?)))
}

pub fn install(app: &Entity<AppWindow>, window: &mut Window, cx: &mut App) {
    let app = app.downgrade();
    if let [server, user, password] = &list("RV_SMOKE_LOGIN")[..] {
        let given = [server.clone(), user.clone(), password.clone()];
        let app = app.clone();
        window.spawn(cx, async move |cx| sign_in(app, given, cx).await).detach();
    }
    if let Some(room) = variable("RV_SMOKE_ROOM") {
        let app = app.clone();
        window.spawn(cx, async move |cx| open(app, room, cx).await).detach();
    }
    if let Some(mode) = variable("RV_SMOKE_UPDATE") {
        let app = app.clone();
        window.spawn(cx, async move |cx| update(app, mode == "install", cx).await).detach();
    }
    let (wanted, unwanted) = (list("RV_SMOKE_EXPECT"), list("RV_SMOKE_EXPECT_ABSENT"));
    if !wanted.is_empty() || !unwanted.is_empty() {
        window.spawn(cx, async move |cx| expect(app, wanted, unwanted, cx).await).detach();
    }
}

async fn wait(cx: &AsyncWindowContext, milliseconds: u64) {
    cx.background_executor().timer(Duration::from_millis(milliseconds)).await;
}

async fn sign_in(app: WeakEntity<AppWindow>, given: [String; 3], cx: &mut AsyncWindowContext) {
    loop {
        wait(cx, 100).await;
        let Ok(page) = app.read_with(cx, |app, _| app.page) else { return };
        match page {
            Page::Starting => continue,
            Page::Chat => return,
            Page::Login => {}
        }
        let _ = app.update_in(cx, |app, window, cx| {
            app.login.update(cx, |login, cx| login.sign_in_as(given, window, cx));
        });
        return;
    }
}

async fn open(app: WeakEntity<AppWindow>, name: String, cx: &mut AsyncWindowContext) {
    loop {
        wait(cx, 200).await;
        let opened = app.update_in(cx, |app, window, cx| {
            app.chat.update(cx, |chat, cx| {
                let rid = chat.rooms.iter().find(|room| room.name == name).map(|room| room.rid.clone());
                rid.map(|rid| chat.open_room(&rid, window, cx)).is_some()
            })
        });
        match opened {
            Ok(false) => {}
            Ok(true) => break,
            Err(_) => return,
        }
    }
    let Some(text) = variable("RV_SMOKE_SEND") else { return };
    wait(cx, 1500).await;
    let _ = app.update_in(cx, |app, window, cx| {
        app.chat.update(cx, |chat, cx| chat.send_text(&text, window, cx));
    });
}

async fn expect(app: WeakEntity<AppWindow>, wanted: Vec<String>, unwanted: Vec<String>, cx: &mut AsyncWindowContext) {
    wait(cx, delay(8000)).await;
    let _ = app.update_in(cx, |app, _, cx| {
        let chat = app.chat.read(cx);
        let texts = chat.list.read(cx).texts();
        println!("smoke: rooms {} messages {}", chat.rooms.len(), texts.len());
        let found = |text: &str| texts.iter().filter(|shown| shown.contains(text)).count();
        for text in &wanted {
            check(&format!("expect {text:?}"), found(text) == 1, found(text));
        }
        for text in &unwanted {
            check(&format!("absent {text:?}"), found(text) == 0, found(text));
        }
        crate::background::quit(cx);
    });
}

async fn update(app: WeakEntity<AppWindow>, install: bool, cx: &mut AsyncWindowContext) {
    wait(cx, 6000).await;
    let card = app.read_with(cx, |app, cx| app.chat.read(cx).notice.clone()).ok().flatten();
    let Some(card) = card.and_then(|card| card.downcast::<updater::Card>().ok()) else {
        return check("update notice shown", false, "");
    };
    println!("smoke: update notice shown=true title={:?}", card.read_with(cx, |card, _| card.title()));
    if !install {
        return;
    }
    card.update(cx, |card, cx| card.act(cx));
    for _ in 0..90 {
        wait(cx, 500).await;
        let title = card.read_with(cx, |card, _| card.title());
        if title == t("update.installed") || title == t("update.failed") {
            let restartable = rv_desktop::updater::can_relaunch();
            return check("update installed", title == t("update.installed") && restartable, (title, restartable));
        }
    }
    check("update installed", false, "no answer");
}
