//! "Nuit Étoilée", the Android app's theme: its colours, fonts and text zoom.

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::OnceLock;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

pub const WINDOW: u32 = 0x0C0B16;
pub const SIDEBAR: u32 = 0x0F0E1C;
pub const RAIL: u32 = 0x08070F;
pub const CARD: u32 = 0x171529;
pub const RAISED: u32 = 0x1E1B33;
pub const BORDER: u32 = 0x2C2946;
pub const LINE: u32 = 0x1E1B33;
pub const TITLE: u32 = 0xF3F0FF;
pub const TEXT: u32 = 0xE7E3F5;
pub const NAME: u32 = 0xC9C3E0;
pub const MUTED: u32 = 0x8F89AB;
pub const FAINT: u32 = 0x7C76A0;
pub const DIM: u32 = 0x6E6890;
pub const PINK: u32 = 0xFF5FA2;
pub const YELLOW: u32 = 0xFFD34E;
pub const CYAN: u32 = 0x34E1D0;
pub const VIOLET: u32 = 0xA78BFA;
pub const LINK: u32 = 0x5CC8FF;
pub const DANGER: u32 = 0xFF7A8A;
pub const ALERT: u32 = 0xFF3B4E;
pub const ONLINE: u32 = 0x3ED67F;
pub const AWAY: u32 = 0xFFC24B;
pub const BUSY: u32 = 0xFF5F6D;
pub const OFFLINE: u32 = 0x5A5573;
pub const INK: u32 = 0x0B0913;
pub const SELECTION: u32 = 0x284D68;

pub const SANS: &str = "Nunito";
pub const DISPLAY: &str = "Baloo 2";
const FONTS: [&[u8]; 6] = [
    include_bytes!("../../rv-gtk/assets/fonts/Nunito_400Regular.ttf"),
    include_bytes!("../../rv-gtk/assets/fonts/Nunito_600SemiBold.ttf"),
    include_bytes!("../../rv-gtk/assets/fonts/Nunito_700Bold.ttf"),
    include_bytes!("../../rv-gtk/assets/fonts/Nunito_800ExtraBold.ttf"),
    include_bytes!("../../rv-gtk/assets/fonts/Baloo2_700Bold.ttf"),
    include_bytes!("../../rv-gtk/assets/fonts/Baloo2_800ExtraBold.ttf"),
];

pub const REGULAR: FontWeight = FontWeight(400.);
pub const SEMIBOLD: FontWeight = FontWeight(600.);
pub const BOLD: FontWeight = FontWeight(700.);
pub const BLACK: FontWeight = FontWeight(800.);

thread_local! {
    static ZOOM: Cell<u32> = const { Cell::new(rv_core::zoom::DEFAULT) };
}

/// The fixed-width font. The Linux text system knows fonts by their own names
/// only, so the one the system means by "monospace" is asked for by name.
pub fn mono() -> &'static str {
    static NAME: OnceLock<&'static str> = OnceLock::new();
    NAME.get_or_init(|| {
        if cfg!(target_os = "macos") {
            return "Menlo";
        }
        if cfg!(windows) {
            return "Consolas";
        }
        let asked = std::process::Command::new("fc-match").args(["-f", "%{family[0]}", "monospace"]).output();
        let name = asked.ok().and_then(|out| String::from_utf8(out.stdout).ok()).filter(|name| !name.is_empty());
        name.map_or("DejaVu Sans Mono", |name| name.leak())
    })
}

static EMOJI: OnceLock<FontFallbacks> = OnceLock::new();

/// Left to itself, the Linux text system draws an emoji with the first font
/// that has it, often a black and white one: the colour font is named, when
/// there is one, as an unknown name would refuse the whole font.
#[cfg(target_os = "linux")]
fn choose_emoji(cx: &App) {
    let known = cx.text_system().all_font_names();
    let asked = std::process::Command::new("fc-match").args(["-f", "%{family[0]}", "emoji"]).output();
    let asked = asked.ok().and_then(|out| String::from_utf8(out.stdout).ok());
    let mut names = asked.into_iter().filter(|name| name.contains("Emoji")).chain(["Noto Color Emoji".to_owned()]);
    if let Some(name) = names.find(|name| known.contains(name)) {
        let _ = EMOJI.set(FontFallbacks::from_fonts(vec![name]));
    }
}

/// `family` with the emoji font after it.
pub fn face(family: &'static str) -> Font {
    Font { fallbacks: EMOJI.get().cloned(), ..font(family) }
}

/// Text on screen that a screen reader reads too. A plain string given to an
/// element is drawn and nothing more. The same text twice from one place needs
/// parents with ids of their own: a debug build stops on two alike.
#[track_caller]
pub fn readable(text: impl Into<SharedString>) -> Text {
    let text = text.into();
    if text.is_empty() {
        return Text::new_inaccessible(text);
    }
    let place = ElementId::CodeLocation(*std::panic::Location::caller());
    Text::new(ElementId::NamedChild(std::sync::Arc::new(place), text.clone()), text)
}

pub trait Sans: Styled {
    /// The app's font, emoji included, for what is under this element.
    fn sans(mut self) -> Self {
        let text = self.text_style();
        text.font_family = Some(SANS.into());
        text.font_fallbacks = EMOJI.get().cloned();
        self
    }
}

impl<E: Styled> Sans for E {}

/// A text size, at the zoom the user chose.
pub fn fs(size: f32) -> Pixels {
    px(size * ZOOM.get() as f32 / 100.)
}

/// Around what has the keyboard's focus.
pub fn ring() -> BoxShadow {
    BoxShadow {
        color: rgb(CYAN).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: false,
    }
}

/// A colour with its alpha, `0xRRGGBB` and 0 to 1.
pub fn alpha(color: u32, alpha: f32) -> Hsla {
    Hsla::from(rgb(color)).opacity(alpha)
}

/// The pink to violet of the main buttons.
pub fn accent_gradient(angle: f32) -> Background {
    gradient(angle, PINK, VIOLET)
}

pub fn gradient(angle: f32, from: u32, to: u32) -> Background {
    linear_gradient(angle, linear_color_stop(rgb(from), 0.), linear_color_stop(rgb(to), 1.))
}

/// Ctrl with +, - or the wheel (`Some(true)` larger), Ctrl + 0 (`None`, back to 100 %).
pub fn zoom(zoom_in: Option<bool>, cx: &mut App) {
    let percent = zoom_in.map_or(rv_core::zoom::DEFAULT, |zoom_in| rv_core::zoom::step(ZOOM.get(), zoom_in));
    if percent == ZOOM.get() {
        return;
    }
    ZOOM.set(percent);
    rv_core::zoom::save(&rv_desktop::config_dir(), percent);
    apply(cx);
    cx.refresh_windows();
}

fn apply(cx: &mut App) {
    Theme::update(cx, |theme| {
        let color = |value: u32| Hsla::from(rgb(value));
        theme.font_family = SANS.into();
        theme.mono_font_family = mono().into();
        theme.font_size = fs(14.);
        theme.radius = px(12.);
        theme.radius_lg = px(16.);
        let c = &mut theme.colors;
        c.background = color(WINDOW);
        c.foreground = color(TITLE);
        c.muted = color(RAISED);
        c.muted_foreground = color(MUTED);
        c.border = color(BORDER);
        c.input = color(BORDER);
        c.ring = color(CYAN);
        c.caret = color(PINK);
        c.selection = alpha(LINK, 0.35);
        c.link = color(LINK);
        c.link_hover = color(CYAN);
        c.accent = color(RAISED);
        c.accent_foreground = color(TITLE);
        c.popover = color(CARD);
        c.popover_foreground = color(TITLE);
        c.primary = color(PINK);
        c.primary_hover = color(0xFF7FB6);
        c.primary_active = color(0xE64F8E);
        c.primary_foreground = color(INK);
        c.button_primary = color(PINK);
        c.button_primary_hover = color(0xFF7FB6);
        c.button_primary_active = color(0xE64F8E);
        c.button_primary_foreground = color(INK);
        c.button = color(RAISED);
        c.button_hover = color(BORDER);
        c.button_active = color(0x3A3660);
        c.button_foreground = color(TITLE);
        c.secondary = color(RAISED);
        c.secondary_hover = color(BORDER);
        c.secondary_active = color(0x3A3660);
        c.secondary_foreground = color(TITLE);
        c.danger = color(DANGER);
        c.danger_foreground = color(INK);
        c.button_danger = color(DANGER);
        c.button_danger_foreground = color(INK);
        c.switch = color(BORDER);
        c.switch_thumb = color(0xFFFFFF);
        c.progress_bar = color(PINK);
        c.list = color(CARD);
        c.list_hover = color(RAISED);
        c.list_active = color(BORDER);
        c.list_active_border = color(PINK);
        c.overlay = alpha(0x05040A, 0.6);
        c.scrollbar_thumb = alpha(MUTED, 0.4);
        c.scrollbar_thumb_hover = alpha(MUTED, 0.7);
        c.group_box = color(CARD);
        c.sidebar = color(SIDEBAR);
        c.sidebar_foreground = color(TITLE);
        c.sidebar_border = color(LINE);
        c.sidebar_accent = color(RAISED);
        c.window_border = color(BORDER);
    });
}

/// The emoji font the AppImage carries: the host may have none.
#[cfg(target_os = "linux")]
fn packaged_emoji(cx: &App) {
    for share in rv_desktop::bundle::share_dirs() {
        let Ok(font) = std::fs::read(share.join("fonts/NotoColorEmoji.ttf")) else { continue };
        if let Err(error) = cx.text_system().add_fonts(vec![Cow::Owned(font)]) {
            eprintln!("The emoji font did not load: {error}");
        }
        return;
    }
}

pub fn load(cx: &mut App) {
    if let Err(error) = cx.text_system().add_fonts(FONTS.iter().map(|font| Cow::Borrowed(*font)).collect()) {
        eprintln!("The app's fonts did not load: {error}");
    }
    #[cfg(target_os = "linux")]
    {
        packaged_emoji(cx);
        choose_emoji(cx);
    }
    ZOOM.set(rv_core::zoom::load(&rv_desktop::config_dir()));
    Theme::change(ThemeMode::Dark, None, cx);
    apply(cx);
}
