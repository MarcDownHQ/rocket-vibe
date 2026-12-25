//! A video attached to a message, played where it is: its first picture and a
//! play badge in a 16:9 frame, then the video in that same frame with its
//! controls, and the whole screen on demand.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::content::FileAttachment;
use rv_desktop::i18n::t;

use crate::assets::icon;
use crate::controls::Controls;
use crate::files::{detail, fetch, names};
use crate::gst_stream::Stream;
use crate::media::{Provider, progress_text};
use crate::pictures::room;
use crate::previews::cached;
use crate::ui::{icon_button, tip};
use crate::{links, style, widgets};

pub struct VideoCard {
    provider: Provider,
    file: FileAttachment,
    status: String,
    /// How much of the file has come, while it does; none when its size is not known.
    received: Option<Option<f32>>,
    /// What to do with the file once it is there.
    wanted: Wanted,
    player: Option<(Entity<Stream>, Entity<Controls>)>,
    /// It was played: the controls stay.
    started: bool,
    withdrawn: bool,
    full: Option<AnyWindowHandle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wanted {
    FirstPicture,
    Play,
    Elsewhere,
}

impl VideoCard {
    pub fn new(provider: Provider, file: FileAttachment, window: &Window, cx: &mut Context<Self>) -> Self {
        let ahead = file.previews_unasked() || cached(&provider, &file);
        let mut card = VideoCard {
            status: detail(&file),
            provider,
            file,
            received: None,
            wanted: Wanted::FirstPicture,
            player: None,
            started: false,
            withdrawn: false,
            full: None,
        };
        if ahead {
            card.fetch(window.window_handle(), cx);
        }
        card
    }

    fn fetch(&mut self, window: AnyWindowHandle, cx: &mut Context<Self>) {
        if self.received.is_some() {
            return;
        }
        self.received = Some(Some(0.));
        let told = |this: &mut Self, received: u64, cx: &mut Context<Self>| {
            this.status = progress_text(received, this.file.size);
            let whole = this.file.size.filter(|size| *size > 0);
            this.received = Some(whole.map(|size| (received as f32 / size as f32).min(1.)));
            cx.notify();
        };
        fetch(&self.provider.clone(), &self.file.clone(), cx, told, move |this, path, cx| {
            this.received = None;
            let wanted = std::mem::replace(&mut this.wanted, Wanted::FirstPicture);
            cx.notify();
            let Some(path) = path else {
                if wanted != Wanted::FirstPicture {
                    this.status = t("file.failed").to_owned();
                }
                return;
            };
            this.status = detail(&this.file);
            if wanted == Wanted::Elsewhere {
                return links::open_file(path, cx, |this, opened, cx| {
                    if !opened {
                        this.status = t("file.no_app").to_owned();
                        cx.notify();
                    }
                });
            }
            let card = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    card.update(cx, |card, cx| card.load(path, wanted == Wanted::Play, window, cx))
                });
            });
        });
        cx.notify();
    }

    fn load(&mut self, path: std::path::PathBuf, play: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.player.is_some() {
            return;
        }
        let stream = cx.new(|cx| Stream::open(path, play, window, cx));
        cx.observe(&stream, |this, stream, cx| {
            if stream.read(cx).playing() && !this.provider.current(&this.file.url) {
                this.withdraw(&stream, cx);
            }
            if stream.read(cx).failed() {
                this.status = t("video.unsupported").to_owned();
            }
            cx.notify();
        })
        .detach();
        let controls = cx.new(|cx| Controls::new(stream.clone(), cx));
        self.player = Some((stream, controls));
        self.started = play;
        cx.notify();
    }

    /// The video may not be seen any more.
    fn withdraw(&mut self, stream: &Entity<Stream>, cx: &mut Context<Self>) {
        stream.update(cx, |stream, cx| {
            stream.pause(cx);
            stream.screen().clone().update(cx, |screen, cx| screen.blank(cx));
        });
        self.withdrawn = true;
        self.player = None;
        if let Some(full) = self.full.take() {
            cx.defer(move |cx| {
                let _ = full.update(cx, |_, window, _| window.remove_window());
            });
        }
    }

    fn play(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.withdrawn {
            return;
        }
        if let Some((stream, _)) = &self.player {
            self.started = true;
            return stream.update(cx, |stream, cx| stream.toggle(cx));
        }
        self.wanted = Wanted::Play;
        if self.received.is_none() {
            self.status = t("file.loading").to_owned();
        }
        self.fetch(window.window_handle(), cx);
    }

    fn open_elsewhere(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.wanted = Wanted::Elsewhere;
        self.fetch(window.window_handle(), cx);
    }

    fn fullscreen(&mut self, cx: &mut Context<Self>) {
        let Some((stream, controls)) = self.player.clone().filter(|_| self.full.is_none()) else { return };
        let (card, title) = (cx.entity(), self.file.title.clone());
        cx.defer(move |cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Fullscreen(Bounds::centered(None, size(px(1280.), px(720.)), cx))),
                titlebar: Some(TitlebarOptions { title: Some(title.into()), ..Default::default() }),
                app_id: Some(rv_desktop::APP_ID.to_owned()),
                inactive_frame_interval: None,
                ..Default::default()
            };
            let (shown, screen) = (card.clone(), stream.read(cx).screen().clone());
            let opened = cx.open_window(options, move |window, cx| {
                cx.new(|cx| FullScreen::new(shown, stream, controls, window, cx))
            });
            cx.spawn(async move |cx| {
                let Ok(window) = opened.await else { return };
                let window: AnyWindowHandle = window.into();
                cx.update(|cx| {
                    screen.update(cx, |screen, _| screen.follow(Some(window)));
                    card.update(cx, |card, _| card.full = Some(window));
                });
            })
            .detach();
        });
    }

    fn frame(&self, cx: &mut Context<Self>) -> AnyElement {
        let player = self.player.as_ref().map(|(stream, controls)| (stream.read(cx), controls.clone()));
        let failed = player.as_ref().is_some_and(|(stream, _)| stream.failed());
        let playing = player.as_ref().is_some_and(|(stream, _)| stream.playing());
        let picture = player.as_ref().map(|(stream, _)| stream.screen().read(cx).picture(false));
        let controls = player.map(|(_, controls)| controls).filter(|_| self.started && !failed);
        let badge = !playing && !failed && !self.withdrawn;
        room("frame", 360., 203.)
            .role(Role::Button)
            .aria_label(t("file.play"))
            .rounded(px(12.))
            .bg(black())
            .cursor_pointer()
            .children(picture.map(|picture| div().absolute().inset_0().child(picture.into_any_element())))
            .when(badge, |frame| {
                frame.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(widgets::play_badge(60.)),
                )
            })
            .children(controls.map(|controls| {
                bar().child(controls).child(
                    div()
                        .id("fullscreen")
                        .role(Role::Button)
                        .aria_label(t("video.fullscreen"))
                        .flex_none()
                        .p(px(6.))
                        .rounded_full()
                        .hover(|b| b.bg(hsla(0., 0., 1., 0.14)))
                        .child(icon(IconName::Maximize).size(px(16.)).text_color(white()))
                        .tooltip(tip(t("video.fullscreen")))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.fullscreen(cx);
                        })),
                )
            }))
            .children(self.received.map(|part| {
                let track = div().absolute().left(px(12.)).right(px(12.)).bottom(px(12.)).h(px(6.)).rounded(px(3.));
                let done = div().h_full().rounded(px(3.)).bg(style::accent_gradient(90.));
                track.overflow_hidden().bg(hsla(0., 0., 1., 0.25)).child(match part {
                    Some(part) => done.w(relative(part)).into_any_element(),
                    None => done
                        .absolute()
                        .w(relative(0.3))
                        .with_animation(
                            "unknown",
                            Animation::new(std::time::Duration::from_millis(1400)).repeat(),
                            |done, at| done.left(relative(at * 1.3 - 0.3)),
                        )
                        .into_any_element(),
                })
            }))
            .on_click(cx.listener(|this, _, window, cx| this.play(window, cx)))
            .into_any_element()
    }
}

/// The foot of a video, where its controls are: a click there does not reach the picture.
fn bar() -> Stateful<Div> {
    div()
        .id("bar")
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .pt(px(18.))
        .px(px(8.))
        .pb(px(4.))
        .flex()
        .items_center()
        .gap(px(4.))
        .bg(linear_gradient(
            0.,
            linear_color_stop(hsla(0., 0., 0., 0.75), 0.),
            linear_color_stop(hsla(0., 0., 0., 0.), 1.),
        ))
        .cursor_default()
        .on_click(|_, _, cx| cx.stop_propagation())
}

impl Render for VideoCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(360.))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .mt(px(4.))
            .text_color(rgb(style::TEXT))
            .child(self.frame(cx))
            .child(
                div().flex().items_center().gap(px(6.)).child(names(&self.file.title, &self.status)).child(
                    icon_button("elsewhere", IconName::ExternalLink, t("video.open_elsewhere"))
                        .on_click(cx.listener(|this, _, window, cx| this.open_elsewhere(window, cx))),
                ),
            )
    }
}

/// The video alone on the screen, over the card that plays it.
struct FullScreen {
    card: WeakEntity<VideoCard>,
    stream: Entity<Stream>,
    controls: Entity<Controls>,
    focus: FocusHandle,
}

impl FullScreen {
    fn new(
        card: Entity<VideoCard>,
        stream: Entity<Stream>,
        controls: Entity<Controls>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&stream, |_, _, cx| cx.notify()).detach();
        cx.observe_release_in(&card, window, |_, _, window, _| window.remove_window()).detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let (closing, screen) = (card.downgrade(), stream.read(cx).screen().downgrade());
        cx.on_release(move |_, cx| {
            let _ = closing.update(cx, |card, _| card.full = None);
            let _ = screen.update(cx, |screen, _| screen.follow(None));
        })
        .detach();
        FullScreen { card: card.downgrade(), stream, controls, focus }
    }

    fn seek(&self, forward: bool, cx: &mut Context<Self>) {
        const LEAP: std::time::Duration = std::time::Duration::from_secs(5);
        self.stream.update(cx, |stream, cx| {
            let (at, _) = stream.at();
            stream.seek(if forward { at + LEAP } else { at.saturating_sub(LEAP) }, cx);
        });
    }
}

impl Render for FullScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picture = self.stream.read(cx).screen().read(cx).picture(false).into_any_element();
        div()
            .id("fullscreen-video")
            .relative()
            .size_full()
            .bg(black())
            .font_family(style::SANS)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| match event.keystroke.key.as_str() {
                "escape" | "f11" | "f" => window.remove_window(),
                "left" => this.seek(false, cx),
                "right" => this.seek(true, cx),
                _ => {}
            }))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    window.remove_window();
                }
                this.stream.update(cx, |stream, cx| stream.toggle(cx));
            }))
            .child(div().absolute().inset_0().child(picture))
            .child(
                bar().px(px(20.)).pb(px(14.)).child(self.controls.clone()).child(
                    icon_button("leave", IconName::Minimize, t("voice_session.exit_fullscreen"))
                        .on_click(|_, window, _| window.remove_window()),
                ),
            )
    }
}
