//! The pieces every call is drawn with, on the voice page and in a call's own
//! window: its control bar, its people's tiles, their video.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::voice::{Snapshot, VideoSource, VoiceController};
use rv_desktop::i18n::{t, tf};
use rv_desktop::voice::{Occupant, ShareStrip};

use crate::assets::icon;
use crate::call_full;
use crate::frames::{Frame, Screen};
use crate::style::{self, fs, readable};
use crate::ui::{self, Pressable, tip};
use crate::widgets::{self, TileSize};

const STAGE: u32 = 0x0C0B16;

/// How often a video looks for a new frame: nothing tells that one came.
const LOOK: Duration = Duration::from_millis(20);

/// Someone's camera or screen, or a share picker's thumbnail, for as long as it is on screen.
pub struct Video {
    screen: Entity<Screen>,
    cover: bool,
    /// Said until the first picture comes.
    waiting: Option<String>,
    _feeding: Task<()>,
}

impl Video {
    fn new(
        voice: VoiceController,
        identity: String,
        source: VideoSource,
        cover: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let screen = cx.new(|cx| Screen::new(window, cx));
        cx.observe(&screen, |_, _, cx| cx.notify()).detach();
        let feed = screen.read(cx).feed();
        let feeding = cx.spawn(async move |this, cx| {
            let mut shown = 0;
            loop {
                let (voice, identity, feed) = (voice.clone(), identity.clone(), feed.clone());
                let serial = cx
                    .background_spawn(async move {
                        let frame = voice.frame(&identity, source)?;
                        if frame.serial != shown {
                            feed.push(Frame::from_rgba(frame.width, frame.height, frame.pixels.to_vec()));
                        }
                        Some(frame.serial)
                    })
                    .await;
                if serial.is_none()
                    && shown != 0
                    && this.update(cx, |this, cx| this.screen.update(cx, |screen, cx| screen.blank(cx))).is_err()
                {
                    return;
                }
                shown = serial.unwrap_or(0);
                cx.background_executor().timer(LOOK).await;
            }
        });
        Video { screen, cover, waiting: None, _feeding: feeding }
    }
}

impl Render for Video {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = self.screen.read(cx);
        let waiting = self.waiting.clone().filter(|_| !screen.has_picture());
        div().relative().size_full().child(screen.picture(self.cover)).children(waiting.map(|waiting| {
            div()
                .id("waiting")
                .role(Role::Status)
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.))
                .text_center()
                .text_size(fs(14.))
                .font_weight(style::BOLD)
                .text_color(rgb(style::MUTED))
                .child(readable(waiting))
        }))
    }
}

/// The video of `identity`, kept while it is drawn; it covers its room, or shows whole.
pub fn video(
    voice: &VoiceController,
    identity: &str,
    source: VideoSource,
    cover: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Video> {
    let key = SharedString::from(format!("video-{identity}-{source:?}-{cover}"));
    let (voice, identity) = (voice.clone(), identity.to_owned());
    window.use_keyed_state(key, cx, |window, cx| Video::new(voice, identity, source, cover, window, cx))
}

/// A button of a call's bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Microphone,
    /// Beside the microphone: devices, volumes, the meter, noise, deafen.
    Menu,
    Deafen,
    Camera,
    Screen,
    Reaction,
    Leave,
}

pub type OnControl = Rc<dyn Fn(Control, Point<Pixels>, &mut Window, &mut App)>;

impl Control {
    /// Its icon and what it does now.
    fn look(self, s: &Snapshot) -> (IconName, &'static str) {
        let muted = !s.microphone || !s.can_publish;
        match self {
            Control::Microphone => (
                if muted { IconName::MicOff } else { IconName::Mic },
                match (s.can_publish, muted) {
                    (false, _) => "voice_session.listening",
                    (true, true) => "voice_session.unmute",
                    (true, false) => "voice_session.mute",
                },
            ),
            Control::Menu => (IconName::ChevronUp, "voice_menu.open"),
            Control::Deafen if s.deafened => (IconName::HeadphoneOff, "voice_session.undeafen"),
            Control::Deafen => (IconName::Headphones, "voice_session.deafen"),
            Control::Camera if s.camera => (IconName::Video, "voice_session.camera_off"),
            Control::Camera => (IconName::Video, "voice_session.camera_on"),
            Control::Screen if s.sharing => (IconName::ScreenShareOff, "voice_session.stop_screen"),
            Control::Screen => (IconName::ScreenShare, "voice_session.share_screen"),
            Control::Reaction => (IconName::FaceSlightlySmiling, "social.react_more"),
            Control::Leave => (IconName::PhoneOff, "voice_session.leave"),
        }
    }

    /// Its ground and its ink.
    fn colors(self, s: &Snapshot, large: bool) -> (Option<u32>, u32) {
        let ground = large.then_some(style::CARD);
        match self {
            Control::Leave if large => (Some(style::BUSY), style::INK),
            Control::Leave => (None, style::DANGER),
            Control::Microphone if !s.microphone || !s.can_publish => (ground, style::DANGER),
            Control::Deafen if s.deafened => (ground, style::DANGER),
            Control::Camera if s.camera => (Some(style::ONLINE), style::INK),
            Control::Screen if s.sharing => (Some(style::ONLINE), style::INK),
            _ => (ground, style::TITLE),
        }
    }

    fn enabled(self, s: &Snapshot) -> bool {
        s.can_publish || !matches!(self, Control::Microphone | Control::Camera | Control::Screen)
    }
}

/// What this side shares, with the button that stops it, or why it stopped.
pub fn share_strip(strip: &ShareStrip, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    use gpui_kit::component::button::Button;
    let ink = if strip.live { style::ONLINE } else { style::AWAY };
    div().flex_none().flex().justify_center().child(
        div()
            .id("share-strip")
            .role(Role::Status)
            .max_w_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(6.))
            .pl(px(14.))
            .pr(px(6.))
            .rounded(px(12.))
            .bg(rgb(style::CARD))
            .child(icon(IconName::ScreenShare).flex_none().size(px(16.)).text_color(rgb(ink)))
            .child(
                div()
                    .min_w_0()
                    .text_size(fs(14.))
                    .font_weight(style::BOLD)
                    .text_color(rgb(ink))
                    .child(readable(strip.text.clone())),
            )
            .child(Button::new("share-strip-button").flex_none().label(strip.button()).on_click(press)),
    )
}

/// The buttons `shown` of a call: large and round under a call, small in the panel.
pub fn controls(id: &'static str, snapshot: &Snapshot, shown: &[Control], large: bool, on: OnControl) -> Div {
    div().flex_none().flex().items_center().gap(px(if large { 8. } else { 2. })).children(shown.iter().map(|control| {
        let control = *control;
        let (name, label) = control.look(snapshot);
        let (ground, ink) = control.colors(snapshot, large);
        let enabled = control.enabled(snapshot);
        let side = match (large, control) {
            (true, Control::Menu) => 28.,
            (true, _) => 48.,
            (false, Control::Menu) => 20.,
            (false, _) => 30.,
        };
        let on = on.clone();
        div()
            .id(SharedString::from(format!("{id}-{control:?}")))
            .pressable(Role::Button)
            .aria_label(t(label))
            .flex_none()
            .w(px(side))
            .h(px(match (large, control) {
                (true, Control::Menu) => 28.,
                (true, _) => 48.,
                _ => 30.,
            }))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .when_some(ground, |button, ground| button.bg(rgb(ground)))
            .tooltip(tip(t(label)))
            .child(icon(name).size(px(if large && control != Control::Menu { 20. } else { 16. })).text_color(rgb(ink)))
            .when(!enabled, |button| button.opacity(0.5))
            .when(enabled, |button| {
                button
                    .cursor_pointer()
                    .hover(move |button| match ground {
                        Some(style::CARD) | None => button.bg(rgb(style::BORDER)),
                        Some(_) => button.opacity(0.88),
                    })
                    .on_click(move |event, window, cx| on(control, event.position(), window, cx))
            })
    }))
}

/// What the microphone, the sound and the camera's buttons do, whatever the call.
pub fn toggle(voice: &VoiceController, control: Control) {
    let (voice, now) = (voice.clone(), voice.snapshot());
    match control {
        Control::Microphone => ui::fire(async move { voice.set_microphone(!now.microphone).await }),
        Control::Deafen => ui::fire(async move { voice.set_deafened(!now.deafened).await }),
        Control::Camera => ui::fire(async move { voice.set_camera(!now.camera).await }),
        _ => {}
    }
}

/// Someone's avatar, in a ring lit while they speak.
pub fn avatar(o: &Occupant, photo: Option<std::sync::Arc<RenderImage>>, size: TileSize, speaking: bool) -> Div {
    let (radius, pad) = match size {
        TileSize::Profile => (34., 3.),
        TileSize::Room => (17., 1.),
        _ => (10., 1.),
    };
    div()
        .flex_none()
        .p(px(pad))
        .rounded(px(radius))
        .border_2()
        .border_color(if speaking { rgb(style::ONLINE).into() } else { transparent_black() })
        .child(widgets::tile(&o.uid, widgets::initial(&o.name), size, false, photo))
}

/// What someone's microphone, sound, camera and screen are doing.
pub fn state_icons(prefix: &str, o: &Occupant) -> Vec<Stateful<Div>> {
    [
        (o.muted, IconName::MicOff, style::DANGER, Some("voice_session.unmute")),
        (o.deafened, IconName::HeadphoneOff, style::DANGER, Some("voice_session.undeafen")),
        (o.muted_here, IconName::VolumeX, style::AWAY, Some("voice_person.muted_here")),
        (o.screen, IconName::Monitor, style::MUTED, None),
        (o.camera, IconName::Video, style::MUTED, None),
    ]
    .into_iter()
    .enumerate()
    .filter(|(_, (on, ..))| *on)
    .map(|(at, (_, name, color, hint))| {
        div()
            .id(SharedString::from(format!("{prefix}-{}-{at}", o.uid)))
            .flex_none()
            .child(icon(name).size(px(13.)).text_color(rgb(color)))
            .when_some(hint, |mark, hint| mark.tooltip(tip(t(hint))))
    })
    .collect()
}

/// A dark card for one person, its border lit while they speak.
pub fn card(speaking: bool) -> Div {
    div()
        .relative()
        .overflow_hidden()
        .rounded(px(16.))
        .bg(rgb(style::CARD))
        .border_2()
        .border_color(rgb(if speaking { style::ONLINE } else { style::BORDER }))
        .when(speaking, |card| {
            card.shadow(vec![BoxShadow {
                color: style::alpha(style::ONLINE, 0.35),
                offset: point(px(0.), px(0.)),
                blur_radius: px(16.),
                spread_radius: px(0.),
                inset: false,
            }])
        })
}

/// The corner button of a video: alone on the whole display.
pub fn expand(id: SharedString, open: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    corner_button(id, IconName::Maximize, "voice_session.fullscreen").on_click(move |_, window, cx| {
        cx.stop_propagation();
        open(window, cx);
    })
}

pub fn corner_button(id: impl Into<ElementId>, name: IconName, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .pressable(Role::Button)
        .aria_label(t(label))
        .absolute()
        .top(px(10.))
        .right(px(10.))
        .size(px(34.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(style::alpha(style::INK, 0.78))
        .cursor_pointer()
        .hover(|button| button.bg(rgb(style::BORDER)))
        .tooltip(tip(t(label)))
        .child(icon(name).size(px(16.)).text_color(white()))
}

/// Who is on a tile, and how it is drawn.
pub struct Tile<'a> {
    pub voice: &'a VoiceController,
    pub who: &'a Occupant,
    /// Whose frames show the camera, when it is this session's to show.
    pub camera: Option<String>,
    pub photo: Option<std::sync::Arc<RenderImage>>,
    pub speaking: bool,
    /// "(you)" after this side's name.
    pub you: bool,
}

/// Someone in a call: their camera filling the tile, or their avatar in its
/// middle, and their name in a corner.
pub fn person_tile(tile: Tile, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let Tile { voice, who, camera, photo, speaking, you } = tile;
    let name = if who.local && you { tf("voice_session.you", &[("name", &who.name)]) } else { who.name.clone() };
    let tag = div()
        .absolute()
        .left(px(10.))
        .bottom(px(10.))
        .max_w(relative(0.9))
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(9.))
        .py(px(3.))
        .rounded(px(8.))
        .bg(style::alpha(style::INK, 0.78))
        .child(div().min_w_0().truncate().text_size(fs(13.)).font_weight(style::BLACK).child(readable(name.clone())))
        .children(state_icons("tile", who));
    card(speaking)
        .size_full()
        .id(SharedString::from(format!("tile-{}", who.uid)))
        .aria_label(name)
        .map(|card| match camera {
            Some(identity) => {
                let open = {
                    let (voice, identity) = (voice.clone(), identity.clone());
                    move |window: &mut Window, cx: &mut App| {
                        call_full::open(&voice, &identity, VideoSource::Camera, false, window, cx);
                    }
                };
                let twice = open.clone();
                card.child(video(voice, &identity, VideoSource::Camera, true, window, cx))
                    .child(expand(SharedString::from(format!("full-{}", who.uid)), open))
                    .on_click(move |event, window, cx| {
                        if event.click_count() == 2 {
                            twice(window, cx);
                        }
                    })
            }
            None => card.flex().items_center().justify_center().child(avatar(who, photo, TileSize::Profile, speaking)),
        })
        .child(tag)
}

/// The shared screen, large, saying it is `waiting` until its picture comes; `follows` whoever shares when it is alone on the display.
pub fn stage(
    voice: &VoiceController,
    identity: &str,
    label: Option<String>,
    waiting: Option<String>,
    follows: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let live = identity == rv_core::voice::LOCAL_PREVIEW && voice.is_external_call() && voice.snapshot().sharing_live();
    let screen = video(voice, identity, VideoSource::Screen, false, window, cx);
    if screen.read(cx).waiting != waiting {
        screen.update(cx, |screen, cx| {
            screen.waiting = waiting;
            cx.notify();
        });
    }
    let open = {
        let (voice, identity) = (voice.clone(), identity.to_owned());
        move |window: &mut Window, cx: &mut App| {
            call_full::open(&voice, &identity, VideoSource::Screen, follows, window, cx);
        }
    };
    let twice = open.clone();
    div()
        .id("stage")
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .rounded(px(20.))
        .bg(rgb(STAGE))
        .border_2()
        .border_color(rgb(style::BORDER))
        .when(live, |stage| stage.border(px(3.)).border_color(rgb(style::ALERT)))
        .child(screen)
        .children(label.map(|label| {
            div()
                .absolute()
                .left(px(12.))
                .bottom(px(12.))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(10.))
                .bg(style::alpha(style::INK, 0.82))
                .text_size(fs(12.))
                .font_weight(style::BOLD)
                .child(readable(label))
        }))
        .child(expand("stage-full".into(), open))
        .when(voice.is_external_call() && identity != rv_core::voice::LOCAL_PREVIEW, |stage| {
            stage.child(call_full::window_button(voice, identity, window, cx))
        })
        .on_click(move |event, window, cx| {
            if event.click_count() == 2 {
                twice(window, cx);
            }
        })
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_listener_cannot_publish() {
        let mut listener = Snapshot { can_publish: false, microphone: true, ..Default::default() };
        assert_eq!(Control::Microphone.look(&listener).1, "voice_session.listening");
        assert!(!Control::Camera.enabled(&listener) && Control::Deafen.enabled(&listener));
        listener.can_publish = true;
        assert_eq!(Control::Microphone.look(&listener).1, "voice_session.mute");
        listener.microphone = false;
        assert_eq!(Control::Microphone.look(&listener).1, "voice_session.unmute");
        assert_eq!(Control::Microphone.colors(&listener, true).1, style::DANGER);
    }
}
