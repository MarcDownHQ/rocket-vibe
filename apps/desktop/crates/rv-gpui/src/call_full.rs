//! A camera or a shared screen alone on the whole display. Escape, a double
//! click or its button come back; it closes with the picture it shows.

use std::time::Duration;

use crate::ui::icon_button;
use crate::viewer::{MOST, STEP, placed, zoomed};
use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::voice::{VideoSource, VoiceController};
use rv_desktop::i18n::t;
use rv_desktop::voice::track_present;

use crate::call_parts::{corner_button, video};

struct Full {
    voice: VoiceController,
    identity: String,
    source: VideoSource,
    focus: FocusHandle,
    zoom: f32,
    pan: Point<Pixels>,
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    frame: Option<Size<DevicePixels>>,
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
        video_view(voice, identity, source, follows, window, cx)
    });
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = opened.await {
            cx.update(|cx| cx.set_global(Shown(Some(handle))));
        }
    })
    .detach();
}

fn video_view(
    voice: VoiceController,
    identity: String,
    source: VideoSource,
    follows: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Full> {
    cx.new(|cx| {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.spawn_in(window, async move |this: WeakEntity<Full>, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this.update_in(cx, |this, window, cx| this.look(follows, window, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        Full { voice, identity, source, focus, zoom: 1., pan: Point::default(), drag: None, frame: None }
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

    fn look(&mut self, follows: bool, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.voice.snapshot();
        if track_present(&now, &self.identity, self.source) {
            if self.zoomable() {
                let frame = self
                    .voice
                    .frame(&self.identity, self.source)
                    .map(|f| size(DevicePixels(f.width as i32), DevicePixels(f.height as i32)));
                if self.frame != frame {
                    self.frame = frame;
                    cx.notify();
                }
            }
            return;
        }
        match now.participants.iter().find(|p| p.screen).filter(|_| follows && now.ended.is_none()) {
            Some(sharer) => {
                self.identity = sharer.identity.clone();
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
        let room = Bounds::new(Point::default(), viewport);
        let shown = self.frame.map_or(room, |real| placed(room, real, self.zoom, self.pan));
        self.pan = shown.center() - room.center();
        let picture = div()
            .id("full-picture")
            .w_full()
            .h(viewport.height)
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
                                event.position - room.center(),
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
        div()
            .id("full")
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
            .when(self.zoomable(), |view| view.child(self.controls(cx)))
            .child(
                corner_button("full-exit", IconName::Minimize, "voice_session.exit_fullscreen")
                    .on_click(|_, window, _| window.remove_window()),
            )
    }
}
