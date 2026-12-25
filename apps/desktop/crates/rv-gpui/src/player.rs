//! A YouTube, Dailymotion or Vimeo link: its picture and its title. The
//! picture plays the video, the title opens it in the browser. On Linux the
//! video has a small window of its own (`rv_desktop::web_helper`); on Windows
//! and macOS rv-native lays the site's player over the card at every frame,
//! cut to the list that scrolls it.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::content::VideoLink;
use rv_desktop::i18n::t;

use crate::cards::link_card;
use crate::media::Provider;
use crate::pictures::{remote, room};
use crate::style::{self, fs, readable};
use crate::ui::{Pressable, icon_button, tip};
use crate::{links, widgets};

pub struct VideoLinkCard {
    provider: Option<Provider>,
    video: VideoLink,
    running: Option<Running>,
}

#[cfg(target_os = "linux")]
type Running = rv_desktop::web_helper::Helper;

#[cfg(any(windows, target_os = "macos"))]
struct Running {
    player: std::rc::Rc<rv_native::Player>,
    /// The card was drawn since the last frame; else it is off screen and the player hides.
    drawn: std::rc::Rc<std::cell::Cell<bool>>,
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
struct Running;

impl VideoLinkCard {
    pub fn new(provider: Option<Provider>, video: VideoLink) -> Self {
        VideoLinkCard { provider, video, running: None }
    }

    pub fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        self.running = self.start(window, cx);
        if self.running.is_none() {
            links::open_uri(&self.video.url, cx);
        }
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.running = None;
        cx.notify();
    }

    #[cfg(target_os = "linux")]
    fn start(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Option<Running> {
        use rv_desktop::web_helper::{self, Event, Order};
        let title = self.video.title.clone().unwrap_or_else(|| self.video.provider.to_owned());
        let (helper, mut events) = web_helper::start(Order::Play {
            provider: self.video.provider.to_owned(),
            id: self.video.id.clone(),
            title,
        })?;
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let heard = this.update(cx, |this, cx| match event {
                    Event::Loaded { url } => println!("native: player loaded {url}"),
                    Event::SignedIn { .. } => {}
                    Event::Browse { url } => links::open_uri(&url, cx),
                    Event::Failed { reason } => {
                        eprintln!("Video not played here: {reason}");
                        links::open_uri(&this.video.url, cx);
                    }
                    Event::Closed => this.stop(cx),
                });
                if heard.is_err() {
                    return;
                }
            }
        })
        .detach();
        Some(helper)
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Running> {
        use rv_core::player::{Navigation, navigation, page, page_url};
        let html = page(self.video.provider, &self.video.id)?;
        let url = page_url(self.video.provider, &self.video.id);
        let decide: rv_native::Decide = |target, main_frame, clicked| match navigation(target, main_frame, clicked) {
            Navigation::Allow => rv_native::Go::Allow,
            Navigation::Browser => rv_native::Go::Browser,
            Navigation::Block => rv_native::Go::Block,
        };
        let player = rv_native::player(native_window(window), &url, &html, decide)
            .inspect_err(|error| eprintln!("Player not made: {error}"))
            .ok()?;
        let running = Running { player: std::rc::Rc::new(player), drawn: std::rc::Rc::default() };
        follow(std::rc::Rc::downgrade(&running.player), running.drawn.clone(), cx.entity_id(), window);
        Some(running)
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    fn start(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<Running> {
        None
    }

    /// The room the player is laid over, where it is a view of this window.
    #[cfg(any(windows, target_os = "macos"))]
    fn over(&self) -> Option<AnyElement> {
        use gpui_kit::component::WindowExt;
        let running = self.running.as_ref()?;
        let (player, drawn) = (running.player.clone(), running.drawn.clone());
        let place = canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                drawn.set(true);
                if window.has_active_dialog(cx) || crate::ui::popup_open(window, cx) {
                    return player.hide();
                }
                let rect = |b: Bounds<Pixels>| rv_native::Rect {
                    x: f32::from(b.origin.x).into(),
                    y: f32::from(b.origin.y).into(),
                    width: f32::from(b.size.width).into(),
                    height: f32::from(b.size.height).into(),
                };
                player.place(rect(bounds), rect(window.content_mask().bounds), window.scale_factor().into());
            },
        );
        Some(room("player", 480., 270.).bg(black()).mt(px(4.)).child(place.absolute().size_full()).into_any_element())
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn over(&self) -> Option<AnyElement> {
        None
    }
}

/// Draws the card again at each frame while its player lives, and hides the
/// player once the card is not drawn any more.
#[cfg(any(windows, target_os = "macos"))]
fn follow(
    player: std::rc::Weak<rv_native::Player>,
    drawn: std::rc::Rc<std::cell::Cell<bool>>,
    view: EntityId,
    window: &Window,
) {
    window.on_next_frame(move |window, cx| {
        let Some(live) = player.upgrade() else { return };
        if !drawn.replace(false) {
            live.hide();
        }
        cx.notify(view);
        follow(player, drawn, view, window);
    });
}

#[cfg(windows)]
fn native_window(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => 0,
    }
}

#[cfg(target_os = "macos")]
fn native_window(_: &Window) -> isize {
    0
}

impl Render for VideoLinkCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = |text: &str, size: f32, color: u32, weight: FontWeight| {
            div()
                .text_size(fs(size))
                .line_height(fs(size * 1.4))
                .text_color(rgb(color))
                .font_weight(weight)
                .child(readable(text.to_owned()))
        };
        let url = self.video.url.clone();
        let heading = div()
            .id("heading")
            .pressable(Role::Link)
            .aria_label(self.video.title.clone().unwrap_or_else(|| url.clone()))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(3.))
            .cursor_pointer()
            .child(line(self.video.provider, 12., style::MUTED, style::REGULAR))
            .children(self.video.title.as_deref().map(|title| line(title, 14., style::TEXT, style::BLACK)))
            .children(self.video.author.as_deref().map(|author| line(author, 13., 0xBDB7D6, style::REGULAR)))
            .tooltip(tip(url.clone()))
            .on_click(move |_, _, cx| links::open_uri(&url, cx));
        let playing = self.running.is_some();
        let picture = self.over().unwrap_or_else(|| {
            let frame = match self.provider.as_ref().zip(self.video.thumbnail.as_deref()) {
                Some((provider, picture)) => remote(provider, picture, 300., 169., window, cx),
                None => room("picture", 300., 169.).bg(rgb(0x0D0B1A)),
            };
            frame
                .mt(px(4.))
                .pressable(Role::Button)
                .aria_label(t("file.play"))
                .cursor_pointer()
                .when(playing, |frame| frame.opacity(0.5))
                .when(!playing, |frame| {
                    frame.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(widgets::play_badge(56.)),
                    )
                })
                .on_click(cx.listener(|this, _, window, cx| this.play(window, cx)))
                .into_any_element()
        });
        link_card()
            .child(div().flex().items_start().gap(px(6.)).child(heading).when(playing, |top| {
                top.child(
                    icon_button("stop", IconName::X, t("player.stop"))
                        .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                )
            }))
            .child(picture)
    }
}
