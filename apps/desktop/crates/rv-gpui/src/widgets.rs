//! The Android kit's signature pieces: gradient avatar tiles, the gradient
//! logotype, the glowing call-to-action, pill fields, the yellow unread
//! capsule and the sync comet.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::live::Presence;
use rv_core::provider::Chat;
use rv_desktop::i18n::t;

use crate::assets::{icon, play};
use crate::media::{self, Provider};
use crate::style::{self, fs, readable};
use crate::ui::Pressable;
use crate::ui::tip;

const BRAND_STOPS: [(u8, u8, u8); 3] = [(0xFF, 0x5F, 0xA2), (0xA7, 0x8B, 0xFA), (0x34, 0xE1, 0xD0)];
const AVATAR_GRADIENTS: [(u32, u32); 7] = [
    (0xFF5FA2, 0xA78BFA),
    (0xA78BFA, 0x5CC8FF),
    (0x5CC8FF, 0x34E1D0),
    (0xFFD34E, 0xFF9BD0),
    (0xFF5FA2, 0xFF9BD0),
    (0x34E1D0, 0xA78BFA),
    (0xFFD34E, 0xFF5FA2),
];
const NEUTRAL: (u32, u32) = (0x8F89AB, 0x5A5573);

/// Same hash as the Android app (`degradeAvatar`, over UTF-16 code units), so
/// a person keeps the same colours on every client.
pub fn gradient_index(key: &str) -> usize {
    let mut h: i32 = 0;
    for unit in key.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(unit as i32);
    }
    ((h as i64).abs() % AVATAR_GRADIENTS.len() as i64) as usize
}

pub fn initial(name: &str) -> String {
    name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileSize {
    Room,
    Message,
    Mini,
    Header,
    Profile,
}

impl TileSize {
    /// Side, corner radius, text size, icon size.
    fn measures(self) -> (f32, f32, f32, f32) {
        match self {
            TileSize::Room => (44., 15., 17.6, 20.),
            TileSize::Message => (34., 12., 13.6, 16.),
            TileSize::Mini => (22., 8., 10., 10.),
            TileSize::Header => (30., 10., 12., 14.),
            TileSize::Profile => (96., 28., 38., 40.),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Glyph {
    Text(SharedString),
    /// A symbolic icon rather than a character: a locked room, a discussion.
    Icon(IconName),
}

impl From<String> for Glyph {
    fn from(text: String) -> Self {
        Glyph::Text(text.into())
    }
}

impl From<&'static str> for Glyph {
    fn from(text: &'static str) -> Self {
        Glyph::Text(text.into())
    }
}

/// Rounded square filled with the person's (or room's) gradient, or its photo.
pub fn tile(key: &str, glyph: impl Into<Glyph>, size: TileSize, neutral: bool, photo: Option<Arc<RenderImage>>) -> Div {
    let (side, radius, text, symbol) = size.measures();
    let holder = div().flex_none().size(px(side)).rounded(px(radius)).overflow_hidden();
    if let Some(photo) = photo {
        return holder.child(img(photo).size(px(side)).rounded(px(radius)).object_fit(ObjectFit::Cover));
    }
    let (from, to) = if neutral { NEUTRAL } else { AVATAR_GRADIENTS[gradient_index(key)] };
    let holder = holder
        .bg(style::gradient(135., from, to))
        .flex()
        .items_center()
        .justify_center()
        .text_color(white())
        .font_family(style::DISPLAY)
        .font_weight(style::BLACK)
        .text_size(px(text))
        .line_height(px(text * 1.4));
    match glyph.into() {
        Glyph::Text(text) => holder.child(readable(text)),
        Glyph::Icon(name) => holder.child(icon(name).size(px(symbol)).text_color(white())),
    }
}

/// A person's photo on whichever server the account speaks to: by username
/// and photo version on Rocket.Chat and Mattermost, by file id on Vibez
/// (`version` is the one or the other), by jid on WhatsApp.
pub fn person_photo(
    chat: &Chat,
    username: &str,
    version: Option<&str>,
    window: &Window,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    use rv_core::media::{AvatarTarget, avatar_path};
    match chat {
        Chat::Legacy(session) => media::image(
            &Provider::RocketChat(session.clone()),
            &avatar_path(AvatarTarget::User(username), version),
            window,
            cx,
        ),
        Chat::Native(_) => native_photo(chat, version?, window, cx),
        Chat::WhatsApp(session) => media::of_bytes(&session.photo(username)?, cx),
    }
}

/// A Vibez photo by file id, or `room:<rid>:<revision>`.
pub fn native_photo(chat: &Chat, id: &str, window: &Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    crate::avatars::image(chat.native()?, id, window, cx)
}

pub fn provider(chat: &Chat) -> Provider {
    match chat {
        Chat::Legacy(session) => Provider::RocketChat(session.clone()),
        Chat::Native(session) => Provider::Vibez(session.clone()),
        Chat::WhatsApp(session) => Provider::WhatsApp(session.clone()),
    }
}

/// A person's tile, with their photo once it is loaded.
pub fn person(
    chat: &Chat,
    username: &str,
    shown: &str,
    version: Option<&str>,
    size: TileSize,
    window: &Window,
    cx: &mut App,
) -> Div {
    let photo = person_photo(chat, username, version, window, cx);
    tile(shown, initial(shown), size, false, photo)
}

fn lerp(a: u8, b: u8, t: f64) -> u32 {
    (a as f64 + (b as f64 - a as f64) * t).round() as u32
}

/// "RocketVibe", each letter tinted along the brand gradient.
pub fn brand(size: f32) -> impl IntoElement {
    let text = "RocketVibe";
    let last = text.chars().count() - 1;
    let runs = text
        .chars()
        .enumerate()
        .map(|(i, c)| {
            let t = i as f64 / last as f64 * (BRAND_STOPS.len() - 1) as f64;
            let at = (t.floor() as usize).min(BRAND_STOPS.len() - 2);
            let (a, b, local) = (BRAND_STOPS[at], BRAND_STOPS[at + 1], t - at as f64);
            let color = lerp(a.0, b.0, local) << 16 | lerp(a.1, b.1, local) << 8 | lerp(a.2, b.2, local);
            TextRun {
                len: c.len_utf8(),
                font: Font { weight: style::BLACK, ..font(style::DISPLAY) },
                color: rgb(color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            }
        })
        .collect();
    div().text_size(fs(size)).line_height(fs(size * 1.3)).child(StyledText::new(text).with_runs(runs))
}

/// Main action: pink-to-violet gradient with a soft pink halo.
pub fn cta(id: impl Into<ElementId>, text: impl Into<SharedString>, enabled: bool) -> Stateful<Div> {
    let text: SharedString = text.into();
    div()
        .id(id)
        .pressable(Role::Button)
        .aria_label(text.clone())
        .h(px(60.))
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(16.))
        .bg(style::accent_gradient(90.))
        .text_color(rgb(style::INK))
        .font_family(style::DISPLAY)
        .font_weight(style::BOLD)
        .text_size(fs(16.))
        .shadow(vec![BoxShadow {
            color: style::alpha(style::PINK, 0.6),
            offset: point(px(0.), px(10.)),
            blur_radius: px(24.),
            spread_radius: px(-6.),
            inset: false,
        }])
        .when(enabled, |b| b.cursor_pointer().active(|b| b.opacity(0.75)))
        .when(!enabled, |b| b.opacity(0.75))
        .child(readable(text))
}

/// A pill-shaped field that rings cyan when focused.
pub fn pill(input: &Entity<InputState>, window: &Window, cx: &App) -> Div {
    let focused = input.read(cx).focus_handle(cx).is_focused(window);
    div()
        .rounded(px(16.))
        .border(px(1.5))
        .border_color(rgb(if focused { style::CYAN } else { style::BORDER }))
        .bg(rgb(style::CARD))
        .when(focused, |field| {
            field.shadow(vec![BoxShadow {
                color: style::alpha(style::CYAN, 0.14),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(3.),
                inset: false,
            }])
        })
        .px(px(6.))
        .py(px(7.5))
        .text_size(fs(15.))
        .font_weight(style::SEMIBOLD)
}

/// A caption over a pill-shaped field.
pub fn pill_field(caption: impl Into<SharedString>, input: &Entity<InputState>, window: &Window, cx: &App) -> Div {
    let caption = caption.into();
    let field = field(input).aria_label(caption.clone());
    captioned(caption, pill(input, window, cx).child(field))
}

/// The text of a pill, at the pill's size.
pub fn field(input: &Entity<InputState>) -> Input {
    Input::new(input).appearance(false).text_size(fs(15.))
}

/// A small caption over a field.
pub fn captioned(caption: impl Into<SharedString>, field: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .ml(px(4.))
                .text_size(fs(12.5))
                .font_weight(style::BOLD)
                .text_color(rgb(style::MUTED))
                .child(readable(caption.into())),
        )
        .child(field)
}

/// Yellow capsule, dark count; `@n` in pink when you were mentioned.
pub fn unread_badge(unread: i64, mentions: i64) -> Div {
    let text = if unread > 99 { "99+".to_owned() } else { unread.to_string() };
    if mentions > 0 { count_badge(format!("@{text}"), style::PINK) } else { count_badge(text, style::YELLOW) }
}

pub fn count_badge(text: impl Into<SharedString>, color: u32) -> Div {
    div()
        .flex_none()
        .h(px(22.))
        .min_w(px(22.))
        .px(px(7.))
        .rounded(px(11.))
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(color))
        .text_color(rgb(style::INK))
        .text_size(fs(12.))
        .font_weight(style::BLACK)
        .child(readable(text.into()))
}

/// A small capsule beside a name: `admin`, `deactivated`, `encrypted`, `bot`.
pub fn badge(text: impl Into<SharedString>, kind: &str) -> Div {
    let (background, color) = match kind {
        "admin" => (style::alpha(style::VIOLET, 0.25), 0xC9B8FF),
        "deactivated" => (style::alpha(style::DANGER, 0.2), style::DANGER),
        "encrypted" => (style::alpha(style::CYAN, 0.18), style::CYAN),
        "bot" => (style::alpha(style::LINK, 0.18), style::LINK),
        _ => (rgb(style::BORDER).into(), style::TITLE),
    };
    div()
        .flex_none()
        .px(px(7.))
        .py(px(1.))
        .rounded_full()
        .bg(background)
        .text_color(rgb(color))
        .text_size(fs(11.))
        .font_weight(style::BLACK)
        .child(readable(text.into()))
}

/// "BOT", beside the name of a bot account (RFC 0003).
pub fn bot_badge() -> Div {
    badge(t("bots.badge"), "bot").text_size(fs(10.)).px(px(6.))
}

pub fn presence_color(presence: Presence) -> u32 {
    match presence {
        Presence::Online => style::ONLINE,
        Presence::Away => style::AWAY,
        Presence::Busy => style::BUSY,
        Presence::Offline => style::OFFLINE,
    }
}

pub fn presence_dot(presence: Presence) -> Div {
    div().flex_none().size(px(9.)).rounded_full().bg(rgb(presence_color(presence)))
}

/// A tile with a presence dot at its foot.
pub fn with_presence(tile: impl IntoElement, presence: Option<Presence>, ground: u32) -> Div {
    div().relative().flex_none().child(tile).children(presence.map(|p| {
        div()
            .id("presence")
            .absolute()
            .right(px(-2.))
            .bottom(px(-2.))
            .size(px(13.))
            .rounded_full()
            .border_2()
            .border_color(rgb(ground))
            .bg(rgb(presence_color(p)))
            .tooltip(tip(t(&format!("presence.{}", p.as_str()))))
    }))
}

/// The four-point star of "New messages": few fonts carry U+2726.
pub fn sparkle(color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let (c, r) = (bounds.center(), bounds.size.width / 2.);
            let waist = r * 0.28;
            let at = |x: Pixels, y: Pixels| point(c.x + x, c.y + y);
            let zero = px(0.);
            let mut path = PathBuilder::fill();
            path.move_to(at(zero, -r));
            path.cubic_bezier_to(at(r, zero), at(waist * 0.4, -waist), at(waist, -waist * 0.4));
            path.cubic_bezier_to(at(zero, r), at(waist, waist * 0.4), at(waist * 0.4, waist));
            path.cubic_bezier_to(at(-r, zero), at(-waist * 0.4, waist), at(-waist, waist * 0.4));
            path.cubic_bezier_to(at(zero, -r), at(-waist, -waist * 0.4), at(-waist * 0.4, -waist));
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(color));
            }
        },
    )
    .size(px(12.))
}

/// A round play badge.
pub fn play_badge(size: f32) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .bg(hsla(0., 0., 0., 0.55))
        .flex()
        .items_center()
        .justify_center()
        .child(play().size(px(size * 0.5)).text_color(white()))
}

/// Thin brand-gradient comet sweeping the window's top edge while syncing.
pub fn comet(active: bool) -> impl IntoElement {
    div().absolute().top_0().left_0().right_0().h(px(3.)).overflow_hidden().when(active, |bar| {
        let part = |from: u32, a: f32, to: u32, b: f32| {
            div().flex_1().h_full().bg(linear_gradient(
                90.,
                linear_color_stop(style::alpha(from, a), 0.),
                linear_color_stop(style::alpha(to, b), 1.),
            ))
        };
        bar.child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(relative(0.3))
                .flex()
                .child(part(style::PINK, 0., style::PINK, 1.))
                .child(part(style::PINK, 1., style::VIOLET, 1.))
                .child(part(style::VIOLET, 1., style::CYAN, 1.))
                .child(part(style::CYAN, 1., style::CYAN, 0.))
                .with_animation("comet", Animation::new(Duration::from_millis(1400)).repeat(), |head, at| {
                    head.left(relative(at * 1.3 - 0.3))
                }),
        )
    })
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn gradient_index_matches_the_android_hash() {
        assert_eq!(gradient_index(""), 0);
        assert_eq!(gradient_index("bob"), (97_717i64 % 7) as usize);
        assert_ne!(gradient_index("bob"), gradient_index("obb"));
        assert!(gradient_index("a-very-long-display-name-that-overflows-32-bits") < AVATAR_GRADIENTS.len());
    }

    #[test]
    fn initial_is_uppercase() {
        assert_eq!(initial("alice"), "A");
        assert_eq!(initial(""), "?");
    }
}
