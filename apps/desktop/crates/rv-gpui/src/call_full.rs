//! A camera or shared screen shown full screen, or a presentation in its own window.

use std::time::Duration;

use crate::ui::icon_button;
use crate::viewer::{MOST, STEP, placed, zoomed};
use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::voice::{VideoSource, VoiceController};
use rv_desktop::i18n::t;
use rv_desktop::voice::{shared_screen_present, track_present};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Fixed,
    Follow,
    Window,
}

use crate::call_parts::{corner_button, video};

struct Full {
    mode: Mode,
    picture: Option<Bounds<Pixels>>,
    voice: VoiceController,
    identity: String,
    source: VideoSource,
    focus: FocusHandle,
    zoom: f32,
    pan: Point<Pixels>,
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    frame: Option<Size<DevicePixels>>,
    live: bool,
}

/// The display full screen now: one at a time.
#[derive(Default)]
struct Shown(Option<AnyWindowHandle>);

impl Global for Shown {}

/// `follows`: when someone else takes the share over, their screen shows instead.
pub fn open(
    voice: &VoiceController,
    identity: &str,
    source: VideoSource,
    follows: bool,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(shown) = cx.default_global::<Shown>().0
        && shown.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    // On the screen the app's window is on, not the primary one.
    let display = window.display(cx);
    let bounds = display.as_ref().map_or_else(|| window.bounds(), |display| display.bounds());
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Fullscreen(bounds)),
        display_id: display.map(|display| display.id()),
        titlebar: None,
        app_id: Some(rv_desktop::APP_ID.to_owned()),
        inactive_frame_interval: None,
        ..Default::default()
    };
    let (voice, identity) = (voice.clone(), identity.to_owned());
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        video_view(voice, identity, source, if follows { Mode::Follow } else { Mode::Fixed }, window, cx)
    });
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = opened.await {
            cx.update(|cx| cx.set_global(Shown(Some(handle))));
        }
    })
    .detach();
}

#[derive(Default)]
struct Separate {
    opening: bool,
    shown: Option<AnyWindowHandle>,
}

pub fn window_button(voice: &VoiceController, identity: &str, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let key = SharedString::from(format!("share-window-{identity}"));
    let slot = window.use_keyed_state(key, cx, |_, _| Separate::default());
    let (voice, identity) = (voice.clone(), identity.to_owned());
    corner_button("stage-window", IconName::ExternalLink, "call.share_window").right(px(54.)).on_click(
        move |_, _, cx| {
            cx.stop_propagation();
            let shown = slot.read(cx).shown;
            if slot.read(cx).opening
                || shown.is_some_and(|handle| handle.update(cx, |_, window, _| window.activate_window()).is_ok())
            {
                return;
            }
            slot.update(cx, |state, _| state.opening = true);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(920.), px(600.)), cx))),
                window_min_size: Some(size(px(320.), px(240.))),
                titlebar: crate::title_bar::options(t("call.shared_screen")),
                app_owns_titlebar_drag: crate::title_bar::OWNS_DRAG,
                app_id: Some(rv_desktop::APP_ID.to_owned()),
                inactive_frame_interval: None,
                ..Default::default()
            };
            let (voice, identity, slot) = (voice.clone(), identity.clone(), slot.clone());
            let opened = gpui_kit::open_window(options, cx, move |window, cx| {
                video_view(voice, identity, VideoSource::Screen, Mode::Window, window, cx)
            });
            cx.spawn(async move |cx| {
                let shown = opened.await.ok().map(|(handle, _)| handle);
                cx.update(|cx| slot.update(cx, |state, _| *state = Separate { opening: false, shown }));
            })
            .detach();
        },
    )
}

fn video_view(
    voice: VoiceController,
    identity: String,
    source: VideoSource,
    mode: Mode,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Full> {
    cx.new(|cx| {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.spawn_in(window, async move |this: WeakEntity<Full>, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this.update_in(cx, |this, window, cx| this.look(window, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        Full {
            mode,
            picture: None,
            voice,
            identity,
            source,
            focus,
            zoom: 1.,
            pan: Point::default(),
            drag: None,
            frame: None,
            live: false,
        }
    })
}

/// Closes the picture shown full screen, if there is one.
pub fn close(cx: &mut App) {
    if let Some(shown) = cx.default_global::<Shown>().0.take() {
        cx.defer(move |cx| {
            let _ = shown.update(cx, |_, window, _| window.remove_window());
        });
    }
}

impl Full {
    fn zoomable(&self) -> bool {
        self.source == VideoSource::Screen && self.voice.is_external_call()
    }

    fn zoom(&mut self, by: f32, anchor: Point<Pixels>, cx: &mut Context<Self>) {
        let next = (self.zoom * by).clamp(1., MOST);
        self.pan = zoomed(self.pan, anchor, next / self.zoom);
        self.zoom = next;
        self.drag = None;
        cx.notify();
    }

    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id, icon, key, factor| {
            icon_button(id, icon, t(key))
                .disabled(if factor > 1. { self.zoom >= MOST } else { self.zoom <= 1. })
                .on_click(cx.listener(move |this, _, _, cx| this.zoom(factor, Point::default(), cx)))
        };
        div()
            .absolute()
            .bottom(px(8.))
            .left(relative(0.5))
            .ml(px(-90.))
            .flex()
            .items_center()
            .justify_center()
            .w(px(180.))
            .gap(px(4.))
            .py(px(4.))
            .rounded_full()
            .bg(crate::style::alpha(crate::style::INK, 0.9))
            .text_color(white())
            .child(button("out", IconName::Minus, "viewer.zoom_out", 1. / STEP))
            .child(div().w(px(50.)).text_center().text_sm().child(format!("{:.0}%", self.zoom * 100.)))
            .child(button("in", IconName::Plus, "viewer.zoom_in", STEP))
            .child(button("fit", IconName::Maximize, "viewer.fit", 1. / MOST))
    }

    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.voice.snapshot();
        let present = if self.mode == Mode::Window {
            shared_screen_present(&now, &self.identity)
        } else {
            track_present(&now, &self.identity, self.source)
        };
        if present {
            if self.zoomable() {
                let frame = self
                    .voice
                    .frame(&self.identity, self.source)
                    .map(|f| size(DevicePixels(f.width as i32), DevicePixels(f.height as i32)));
                let live = self.identity == rv_core::voice::LOCAL_PREVIEW && now.sharing_live();
                if self.frame != frame || self.live != live {
                    self.live = live;
                    self.frame = frame;
                    cx.notify();
                }
            }
            return;
        }
        match now.participants.iter().find(|p| p.screen).filter(|_| self.mode == Mode::Follow && now.ended.is_none()) {
            Some(sharer) => {
                self.identity = if sharer.local && self.voice.is_external_call() {
                    rv_core::voice::LOCAL_PREVIEW.to_owned()
                } else {
                    sharer.identity.clone()
                };
                self.live = false;
                self.zoom = 1.;
                self.pan = Point::default();
                self.drag = None;
                self.frame = None;
                cx.notify();
            }
            None => window.remove_window(),
        }
    }
}

impl Render for Full {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut viewport = window.viewport_size();
        if self.zoomable() {
            viewport.height = (viewport.height - px(56.)).max(px(1.));
        }
        let windowed = self.mode == Mode::Window;
        let bounds = self.picture.unwrap_or(Bounds::new(Point::default(), viewport));
        let room = Bounds::new(Point::default(), bounds.size);
        let shown = self.frame.map_or(room, |real| placed(room, real, self.zoom, self.pan));
        self.pan = shown.center() - room.center();
        let picture = div()
            .id("full-picture")
            .w_full()
            .when(!windowed, |picture| picture.h(viewport.height))
            .when(windowed, |picture| {
                let view = cx.weak_entity();
                let previous = self.picture;
                picture.h_full().child(
                    canvas(
                        move |bounds, _, cx| {
                            if Some(bounds) != previous {
                                cx.defer(move |cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.picture = Some(bounds);
                                        cx.notify();
                                    });
                                });
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left(shown.left())
                    .top(shown.top())
                    .w(shown.size.width)
                    .h(shown.size.height)
                    .child(video(&self.voice, &self.identity, self.source, false, window, cx)),
            )
            .on_click(|event, window, _| {
                if event.click_count() == 2 {
                    window.remove_window();
                }
            })
            .when(self.zoomable(), |picture| {
                picture
                    .cursor(if self.zoom > 1. { CursorStyle::OpenHand } else { CursorStyle::Arrow })
                    .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                        let delta = event.delta.pixel_delta(px(20.)).y;
                        if delta != px(0.) {
                            this.zoom(
                                if delta > px(0.) { STEP } else { 1. / STEP },
                                event.position - bounds.center(),
                                cx,
                            );
                        }
                        cx.stop_propagation();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, _| {
                            this.drag = Some((event.position, this.pan));
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        if let Some((down, pan)) = this.drag.filter(|_| event.dragging() && this.zoom > 1.) {
                            this.pan = pan + (event.position - down);
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.drag = None))
            });
        let content = div()
            .id("full")
            .when(windowed, |view| view.pb(px(56.)))
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .bg(black())
            .on_key_down(|event, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            })
            .child(picture)
            .when(self.live, |view| {
                view.child(div().absolute().inset_0().border(px(3.)).border_color(rgb(crate::style::ALERT)))
            })
            .when(self.zoomable(), |view| view.child(self.controls(cx)))
            .when(!windowed, |view| {
                view.child(
                    corner_button("full-exit", IconName::Minimize, "voice_session.exit_fullscreen")
                        .on_click(|_, window, _| window.remove_window()),
                )
            });
        if windowed {
            crate::title_bar::titled(t("call.shared_screen"), |_, _| true, content, window).into_any_element()
        } else {
            content.into_any_element()
        }
    }
}
