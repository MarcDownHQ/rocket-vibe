//! `RV_SMOKE_GALLERY=1`: a window of sample messages and a composer, no
//! server needed, so CI can show how text, emoji and times line up on each
//! system and that a package carries what the app needs.
//!
//!   RV_SMOKE_MEDIA=<files>   `|`-separated audio and video files, each must play
//!   RV_SMOKE_CALL=<url>      the call window opened on <url>
//!   RV_SMOKE_PLAYER=<YouTube|Dailymotion|Vimeo>:<id>  the video played in its card
//!   RV_SMOKE_SOAK=<seconds>  rows, toasts and badge churned that long

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Instant;

use gpui_kit::*;
use rv_core::content::VideoLink;
use rv_core::store::MessageRow;

use super::{FAILED, list, size, variable, wait};
use crate::composer::Composer;
use crate::gst_stream::{Stream, Track};
use crate::message_list::MessageList;
use crate::player::VideoLinkCard;
use crate::style;
use crate::style::Sans;

struct Gallery {
    list: Entity<MessageList>,
    composer: Entity<Composer>,
    player: Option<Entity<VideoLinkCard>>,
    media: Vec<(String, Entity<Stream>)>,
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pictures = self.media.iter().map(|(_, stream)| {
            let picture = stream.read(cx).screen().read(cx).picture(false);
            div().w(px(240.)).h(px(135.)).child(picture)
        });
        let pictures = div().flex().children(pictures.collect::<Vec<_>>());
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(style::WINDOW))
            .sans()
            .text_color(rgb(style::TEXT))
            .child(div().flex_1().min_h_0().child(self.list.clone()))
            .children(self.player.clone().map(|player| div().px(px(60.)).child(player)))
            .child(pictures)
            .child(self.composer.clone())
    }
}

fn samples() -> Vec<MessageRow> {
    let now = chrono::Local::now().timestamp_millis();
    let row = |id: &str, author: &str, text: &str, ts: i64| MessageRow {
        id: id.into(),
        rid: "gallery".into(),
        ts,
        text: Some(text.into()),
        author: Some(author.into()),
        author_id: author.into(),
        ..Default::default()
    };
    vec![
        row("1", "alice", "Emoji inline 😄 hello 🎉 world 🚀 and a 👍 end", now - 120_000),
        row("2", "alice", "Line with 🇫🇷 flags 🇬🇧 and ❤️ hearts, then *bold* text", now - 60_000),
        row("3", "bob", "😀", now - 1),
        row("4", "bob", "Mixed: café, naïve, 日本語, emoji 👩‍💻 at the end 🙂", now),
    ]
}

fn video(given: &str) -> Option<VideoLink> {
    let (provider, id) = given.split_once(':')?;
    let (provider, url) = match provider {
        "Dailymotion" => ("Dailymotion", format!("https://www.dailymotion.com/video/{id}")),
        "Vimeo" => ("Vimeo", format!("https://vimeo.com/{id}")),
        _ => ("YouTube", format!("https://www.youtube.com/watch?v={id}")),
    };
    Some(VideoLink { provider, id: id.to_owned(), url, thumbnail: None, title: None, author: None })
}

pub fn start(cx: &mut App) -> bool {
    if variable("RV_SMOKE_GALLERY").as_deref() != Some("1") {
        return false;
    }
    let bounds = Bounds::centered(None, size().unwrap_or(gpui_kit::size(px(900.), px(600.))), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions { title: Some("RocketVibe gallery".into()), ..Default::default() }),
        app_id: Some(rv_desktop::APP_ID.to_owned()),
        inactive_frame_interval: None,
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, |window, cx| {
        #[cfg(windows)]
        rv_native::set_window(crate::background::handle(window));
        let messages = cx.new(|cx| {
            let mut list = MessageList::new(None, cx);
            list.set_rows(samples(), cx);
            list
        });
        let gallery = cx.new(|cx| Gallery {
            composer: cx.new(|cx| {
                let mut composer = Composer::new(&messages, window, cx);
                composer.set_text("Draft 😊 with emoji", window, cx);
                composer
            }),
            list: messages,
            player: variable("RV_SMOKE_PLAYER").and_then(|given| video(&given)).map(|video| {
                let card = cx.new(|_| VideoLinkCard::new(None, video));
                card.update(cx, |_, cx| cx.defer_in(window, |card, window, cx| card.play(window, cx)));
                card
            }),
            media: list("RV_SMOKE_MEDIA")
                .into_iter()
                .map(|file| {
                    let path = PathBuf::from(&file);
                    let track = if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mp4")) {
                        Track::Video
                    } else {
                        Track::Audio
                    };
                    let stream = cx.new(|cx| Stream::open(path, track, true, window, cx));
                    stream.update(cx, |stream, cx| stream.set_muted(true, cx));
                    (file, stream)
                })
                .collect(),
        });
        toasts(window, cx);
        media(&gallery, window, cx);
        if let Some(url) = variable("RV_SMOKE_CALL") {
            window
                .spawn(cx, async move |cx| {
                    wait(cx, 1500).await;
                    let opened = cx.update(|_, cx| crate::call_window::open(&url, "smoke", cx));
                    println!("smoke: call window asked for {url}: {opened:?}");
                })
                .detach();
        }
        if let Some(seconds) = variable("RV_SMOKE_SOAK").and_then(|seconds| seconds.parse().ok()) {
            soak(gallery.read(cx).list.clone(), seconds, window, cx);
        }
        cx.activate(true);
        gallery
    });
    crate::leave_without(opened, cx);
    true
}

/// CI machines have no sound card, so how far a file got is only reported.
fn media(gallery: &Entity<Gallery>, window: &mut Window, cx: &mut App) {
    let gallery = gallery.downgrade();
    window
        .spawn(cx, async move |cx| {
            wait(cx, 4000).await;
            let _ = gallery.read_with(cx, |gallery, cx| {
                for (file, stream) in &gallery.media {
                    let stream = stream.read(cx);
                    let okay = stream.ready(cx) && !stream.failed();
                    println!("smoke: media {file} {} (played {:?})", if okay { "ok" } else { "FAILED" }, stream.at().0);
                    if !okay {
                        FAILED.store(true, Ordering::SeqCst);
                    }
                }
            });
        })
        .detach();
}

/// A plain square picture for the rich toast, as a `file:` URI.
fn picture(name: &str, size: u32) -> Option<String> {
    let folder = gstreamer::glib::user_cache_dir().join("rocket-vibe-rs").join("notifications");
    std::fs::create_dir_all(&folder).ok()?;
    let file = folder.join(format!("smoke-{name}.png"));
    image::RgbaImage::from_pixel(size, size, image::Rgba([0x48, 0xd4, 0xcc, 0xff])).save(&file).ok()?;
    url::Url::from_file_path(&file).ok().map(String::from)
}

fn toasts(window: &mut Window, cx: &mut App) {
    rv_native::init(rv_desktop::APP_ID, "RocketVibe", Box::new(|event| println!("smoke: native event {event:?}")));
    let reply = Some(rv_native::ReplyLabels { placeholder: "Reply", send: "Send" });
    rv_native::show(&rv_native::Toast {
        room: "gallery",
        message: "1",
        title: "bob",
        body: "A native notification 🎉",
        reply,
        ..Default::default()
    });
    // Everything a message toast can carry: Windows refuses malformed XML
    // ("Toast not shown" in the log) and counts it otherwise.
    let (avatar, image) = (picture("avatar", 128), picture("picture", 400));
    rv_native::show(&rv_native::Toast {
        room: "gallery-rich",
        message: "2",
        title: "bob",
        body: "A rich notification ✨",
        reply,
        header: Some("#gallery"),
        avatar: avatar.as_deref(),
        image: image.as_deref(),
        quick: Some(rv_native::QuickActions { reactions: &rv_native::QUICK_REACTIONS, mark_read: "Mark as read" }),
        silent: true,
        ..Default::default()
    });
    println!("smoke: native notifications available {}", rv_native::available());
    window
        .spawn(cx, async move |cx| {
            wait(cx, 2000).await;
            rv_native::badge(3, false);
            wait(cx, 1500).await;
            println!("smoke: native toasts delivered {:?}", rv_native::delivered());
        })
        .detach();
}

/// The platform paths a random crash could hide in, several times a second.
fn soak(list: Entity<MessageList>, seconds: u64, window: &mut Window, cx: &mut App) {
    let list = list.downgrade();
    window
        .spawn(cx, async move |cx| {
            let started = Instant::now();
            let mut round = 0u32;
            while started.elapsed().as_secs() < seconds {
                wait(cx, 150).await;
                round += 1;
                let drawn = list.update(cx, |list, cx| {
                    list.clear(cx);
                    list.set_rows(samples(), cx);
                });
                if drawn.is_err() {
                    return;
                }
                rv_native::badge(i64::from(round % 12), round.is_multiple_of(3));
                if round.is_multiple_of(5) {
                    rv_native::show(&rv_native::Toast {
                        room: if round.is_multiple_of(2) { "soak-a" } else { "soak-b" },
                        message: "1",
                        title: "bob",
                        body: &format!("Soak round {round} 🎉"),
                        ..Default::default()
                    });
                }
                if round.is_multiple_of(7) {
                    rv_native::withdraw("soak-a");
                }
            }
            println!("smoke: soak survived {round} rounds in {seconds} s");
        })
        .detach();
}
