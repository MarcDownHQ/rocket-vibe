//! What plays, pauses, moves and sets the volume of a `Stream`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::*;
use rv_desktop::i18n::t;

use crate::assets::icon;
use crate::gst_stream::{Stream, clock};
use crate::style::{self, fs, readable};
use crate::ui::Pressable;
use crate::ui::tip;

pub struct Controls {
    stream: Entity<Stream>,
    /// The bar being dragged, by its id.
    held: Rc<Cell<Option<&'static str>>>,
}

type Set = Rc<dyn Fn(f32, &mut Window, &mut App)>;

impl Controls {
    pub fn new(stream: Entity<Stream>, cx: &mut Context<Self>) -> Self {
        cx.observe(&stream, |_, _, cx| cx.notify()).detach();
        Controls { stream, held: Rc::default() }
    }

    fn button(id: &'static str, name: IconName, label: &'static str) -> Stateful<Div> {
        div()
            .id(id)
            .pressable(Role::Button)
            .aria_label(label)
            .flex_none()
            .size(px(28.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|b| b.bg(hsla(0., 0., 1., 0.14)))
            .child(icon(name).size(px(16.)).text_color(white()))
            .tooltip(tip(label))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    /// A bar from 0 to 1, set where it is pressed and dragged.
    fn dial(&self, id: &'static str, label: &'static str, value: f32, set: Set) -> Stateful<Div> {
        let held = self.held.clone();
        let bar = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, _| {
                let knob = px(10.);
                let run = bounds.size.width - knob;
                let line = |width: Pixels| {
                    Bounds::new(point(bounds.left() + knob / 2., bounds.center().y - px(2.)), size(width, px(4.)))
                };
                let done = run * value.clamp(0., 1.);
                window.paint_quad(fill(line(run), hsla(0., 0., 1., 0.25)).corner_radii(px(2.)));
                window.paint_quad(fill(line(done), rgb(style::PINK)).corner_radii(px(2.)));
                let at = point(bounds.left() + done, bounds.center().y - knob / 2.);
                window.paint_quad(fill(Bounds::new(at, size(knob, knob)), white()).corner_radii(knob / 2.));
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                let share = move |x: Pixels| ((x - bounds.left() - knob / 2.) / run.max(px(1.))).clamp(0., 1.);
                let (pressed, hold) = (set.clone(), held.clone());
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                        hold.set(Some(id));
                        cx.stop_propagation();
                        pressed(share(event.position.x), window, cx);
                    }
                });
                let (moved, hold) = (set.clone(), held.clone());
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.bubble() || hold.get() != Some(id) {
                        return;
                    }
                    if event.pressed_button == Some(MouseButton::Left) {
                        moved(share(event.position.x), window, cx);
                    } else {
                        hold.set(None);
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, _| held.set(None));
            },
        );
        div().id(id).role(Role::Slider).aria_label(label).h(px(20.)).child(bar.size_full())
    }
}

impl Render for Controls {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stream = self.stream.read(cx);
        let ((at, whole), playing, muted, volume) = (stream.at(), stream.playing(), stream.muted(), stream.volume());
        let on = |run: fn(&mut Stream, &mut Context<Stream>)| {
            let stream = self.stream.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| stream.update(cx, run)
        };
        let (seeking, louder) = (self.stream.clone(), self.stream.clone());
        let reached = if whole.is_zero() { 0. } else { at.as_secs_f32() / whole.as_secs_f32() };
        let time = |at: Duration| {
            div()
                .flex_none()
                .text_size(fs(12.))
                .font_weight(style::SEMIBOLD)
                .text_color(white())
                .child(readable(clock(at)))
        };
        let (play, words) =
            if playing { (IconName::Pause, t("video.pause")) } else { (IconName::Play, t("file.play")) };
        let (speaker, sound) =
            if muted { (IconName::VolumeX, t("video.unmute")) } else { (IconName::Volume2, t("video.mute")) };
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(Self::button("play", play, words).on_click(on(Stream::toggle)))
            .child(time(at))
            .child(
                self.dial(
                    "position",
                    t("video.position"),
                    reached,
                    Rc::new(move |share, _, cx| {
                        seeking.update(cx, |stream, cx| stream.seek(stream.at().1.mul_f32(share), cx));
                    }),
                )
                .flex_1()
                .min_w(px(40.)),
            )
            .child(time(whole))
            .child(
                Self::button("mute", speaker, sound).on_click(on(|stream, cx| stream.set_muted(!stream.muted(), cx))),
            )
            .child(
                self.dial(
                    "volume",
                    t("video.volume"),
                    if muted { 0. } else { volume as f32 },
                    Rc::new(move |share, _, cx| {
                        louder.update(cx, |stream, cx| stream.set_volume(share.into(), cx));
                    }),
                )
                .flex_none()
                .w(px(56.)),
            )
    }
}
