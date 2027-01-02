//! The menus of a call: beside the microphone, the devices, the volumes and
//! the microphone's level; on someone, how they play here; what to share.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{Disableable, IndexPath, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::voice::{
    Device, PersonVolume, ScreenKind, ScreenQuality, ScreenSource, VideoSource, VoiceController, thumbnail,
};
use rv_desktop::i18n::{t, tf};
use rv_desktop::voice::{
    choose_device, chosen_device, device_labels, save_listening, save_share_quality, share_quality,
};

use crate::assets::icon;
use crate::call_parts::video;
use crate::style::{self, fs, readable};
use crate::ui::{self, Act, Pressable, Tasks, tip};

fn heading(key: &str) -> Div {
    div().text_size(fs(11.)).font_weight(style::BLACK).text_color(rgb(style::MUTED)).child(readable(t(key)))
}

fn line() -> Div {
    div().h(px(1.)).bg(rgb(style::BORDER))
}

/// A volume, 0 to 200 %.
fn slider<T: 'static>(
    volume: f32,
    window: &Window,
    cx: &mut Context<T>,
    set: impl Fn(&mut T, f32, bool, &mut Context<T>) + 'static,
) -> Entity<SliderState> {
    let state = cx.new(|_| SliderState::new().min(0.).max(200.).step(1.).default_value((volume * 100.).round()));
    cx.subscribe_in(&state, window, move |this, _, event: &SliderEvent, _, cx| {
        let (value, released) = match event {
            SliderEvent::Change(value) => (value, false),
            SliderEvent::Release(value) => (value, true),
        };
        set(this, value.end() / 100., released, cx);
        cx.notify();
    })
    .detach();
    state
}

fn volume_row(state: &Entity<SliderState>, label: &'static str, cx: &App) -> Div {
    let value = state.read(cx).value().end();
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .flex_1()
                .relative()
                .child(div().absolute().left(relative(0.5)).bottom(px(-3.)).w(px(1.)).h(px(4.)).bg(rgb(style::DIM)))
                .child(Slider::new(state).accessibility_label(t(label))),
        )
        .child(div().w(px(46.)).text_right().text_size(fs(13.)).child(readable(format!("{value:.0} %"))))
}

enum Devices {
    Loading,
    Failed,
    Listed(Vec<Device>, Vec<Device>),
}

/// A Vibez session's: what is chosen is this machine's, kept for the next call.
struct Kept {
    session: Arc<NativeSession>,
    settings: Act,
    output: Entity<SliderState>,
}

pub struct VoiceMenu {
    voice: VoiceController,
    kept: Option<Kept>,
    devices: Devices,
    /// The list unfolded: the microphones (`true`) or the speakers.
    unfolded: Option<bool>,
    input: Entity<SliderState>,
    _meter: Option<Task<()>>,
}

impl VoiceMenu {
    fn new(
        voice: VoiceController,
        kept: Option<(Arc<NativeSession>, Act)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let lister = voice.clone();
        cx.work(async move { lister.devices().await }, |this, devices, cx| {
            this.devices = match devices {
                Ok((inputs, outputs)) => Devices::Listed(inputs, outputs),
                Err(error) => {
                    eprintln!("voice: devices not listed: {}", error.code());
                    Devices::Failed
                }
            };
            cx.notify();
        });
        let listening = voice.listening();
        let input = slider(listening.input_volume, window, cx, |this: &mut Self, volume, released, _| {
            let (voice, session) = (this.voice.clone(), this.saved(released));
            ui::fire(async move {
                voice.set_input_volume(volume).await;
                session.iter().for_each(|session| save_listening(session));
            });
        });
        let meter = kept.is_some().then(|| {
            cx.spawn(async move |this, cx| {
                while this.update(cx, |_, cx| cx.notify()).is_ok() {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                }
            })
        });
        let kept = kept.map(|(session, settings)| {
            let output = slider(listening.output_volume, window, cx, |this: &mut Self, volume, released, _| {
                let (voice, session) = (this.voice.clone(), this.saved(released));
                ui::fire(async move {
                    voice.set_output_volume(volume).await;
                    session.iter().for_each(|session| save_listening(session));
                });
            });
            Kept { session, settings, output }
        });
        VoiceMenu { voice, kept, devices: Devices::Loading, unfolded: None, input, _meter: meter }
    }

    /// The session whose choices to save, once the slider is let go.
    fn saved(&self, released: bool) -> Option<Arc<NativeSession>> {
        self.kept.as_ref().filter(|_| released).map(|kept| kept.session.clone())
    }

    /// The names to choose from, and which one is now.
    fn choices(&self, devices: &[Device], input: bool) -> (Vec<String>, usize) {
        match &self.kept {
            Some(kept) => (device_labels(devices), chosen_device(&kept.session, devices, input)),
            None => {
                let (inputs, outputs) = self.voice.selected_devices();
                let chosen = if input { inputs } else { outputs };
                let at = devices
                    .iter()
                    .position(|d| chosen.as_deref() == Some(d.id.as_str()))
                    .or_else(|| devices.iter().position(|d| d.default));
                (devices.iter().map(|d| d.name.clone()).collect(), at.unwrap_or(0))
            }
        }
    }

    fn choose(&mut self, input: bool, at: usize, cx: &mut Context<Self>) {
        self.unfolded = None;
        cx.notify();
        let Devices::Listed(inputs, outputs) = &self.devices else { return };
        let devices = if input { inputs } else { outputs };
        if let Some(kept) = &self.kept {
            return choose_device(&kept.session, devices, input, at);
        }
        let Some(id) = devices.get(at).map(|d| d.id.clone()) else { return };
        let voice = self.voice.clone();
        ui::fire(async move { if input { voice.select_input(&id).await } else { voice.select_output(&id).await } });
    }

    fn device(&self, input: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (names, chosen) = match &self.devices {
            Devices::Loading => (vec![], t("voice_settings.loading").to_owned()),
            Devices::Failed => (vec![], t("voice_settings.failed").to_owned()),
            Devices::Listed(inputs, outputs) => {
                let (names, at) = self.choices(if input { inputs } else { outputs }, input);
                let chosen = names.get(at).cloned().unwrap_or_default();
                (names, chosen)
            }
        };
        let open = self.unfolded == Some(input) && !names.is_empty();
        let id = if input { "input-device" } else { "output-device" };
        let label = t(if input { "voice_menu.input_device" } else { "voice_menu.output_device" });
        div()
            .rounded(px(10.))
            .bg(rgb(style::RAISED))
            .border_1()
            .border_color(rgb(style::BORDER))
            .child(
                div()
                    .id(id)
                    .pressable(Role::Button)
                    .aria_label(format!("{label}, {chosen}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(7.))
                    .text_size(fs(13.5))
                    .child(div().flex_1().min_w_0().truncate().child(readable(chosen.clone())))
                    .child(icon(if open { IconName::ChevronUp } else { IconName::ChevronDown }).size(px(14.)))
                    .when(names.is_empty(), |row| row.opacity(0.6))
                    .when(!names.is_empty(), |row| {
                        row.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                            this.unfolded = (this.unfolded != Some(input)).then_some(input);
                            cx.notify();
                        }))
                    }),
            )
            .when(open, |list| {
                list.child(div().id("devices").max_h(px(180.)).overflow_y_scroll().p(px(4.)).children(
                    names.into_iter().enumerate().map(|(at, name)| {
                        let current = name == chosen;
                        div()
                            .id((id, at))
                            .pressable(Role::MenuItem)
                            .aria_label(name.clone())
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(8.))
                            .py(px(5.))
                            .rounded(px(8.))
                            .text_size(fs(13.5))
                            .cursor_pointer()
                            .hover(|row| row.bg(rgb(style::BORDER)))
                            .child(div().flex_1().min_w_0().truncate().child(readable(name)))
                            .when(current, |row| row.child(icon(IconName::Check).size(px(14.))))
                            .on_click(cx.listener(move |this, _, _, cx| this.choose(input, at, cx)))
                    }),
                ))
            })
    }

    fn noise(&self, cx: &mut Context<Self>) -> impl IntoElement {
        Checkbox::new("noise")
            .label(t("voice_settings.noise"))
            .tooltip(t("voice_settings.noise_hint"))
            .checked(self.voice.listening().noise_suppression)
            .on_change(cx.listener(|this, on: &bool, _, cx| {
                let (voice, session, on) = (this.voice.clone(), this.saved(true), *on);
                cx.work(
                    async move {
                        voice.set_noise_suppression(on).await;
                        session.iter().for_each(|session| save_listening(session));
                    },
                    |_, _, cx| cx.notify(),
                );
            }))
    }
}

/// The microphone's level, in 24 blocks.
fn meter(level: f32) -> impl IntoElement {
    let lit = (level * 24.).round() as usize;
    div().flex().gap(px(2.)).children((0..24).map(move |at| {
        div().flex_1().h(px(8.)).rounded(px(2.)).bg(rgb(if at < lit { style::ONLINE } else { style::BORDER }))
    }))
}

impl Render for VoiceMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let column = div().w(px(320.)).flex().flex_col().gap(px(8.)).p(px(14.));
        let Some(kept) = &self.kept else {
            return column
                .child(heading("call.microphone"))
                .child(self.device(true, cx))
                .child(heading("call.speaker"))
                .child(self.device(false, cx))
                .child(self.noise(cx))
                .child(heading("voice_menu.input_volume"))
                .child(volume_row(&self.input, "voice_menu.input_volume", cx));
        };
        let settings = kept.settings.clone();
        column
            .child(heading("voice_menu.input_device"))
            .child(self.device(true, cx))
            .child(heading("voice_menu.output_device"))
            .child(self.device(false, cx))
            .child(line())
            .child(heading("voice_menu.input_volume"))
            .child(volume_row(&self.input, "voice_menu.input_volume", cx))
            .child(heading("voice_menu.input_level"))
            .child(meter(self.voice.input_level()))
            .child(heading("voice_menu.output_volume"))
            .child(volume_row(&kept.output, "voice_menu.output_volume", cx))
            .child(line())
            .child(self.noise(cx))
            .child(
                Checkbox::new("deafen")
                    .label(t("voice_menu.deafen"))
                    .checked(self.voice.snapshot().deafened)
                    .on_change(cx.listener(|this, on: &bool, _, _| {
                        let (voice, on) = (this.voice.clone(), *on);
                        ui::fire(async move { voice.set_deafened(on).await });
                    })),
            )
            .child(div().flex().child(Button::new("voice-settings").ghost().label(t("voice_menu.settings")).on_click(
                move |_, window, cx| {
                    ui::close_popup(window, cx);
                    settings(window, cx);
                },
            )))
    }
}

/// Opens the menu at `at`. `kept`: a Vibez session, whose choices are
/// remembered, and the way to its settings.
pub fn open(
    voice: &VoiceController,
    kept: Option<(Arc<NativeSession>, Act)>,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let menu = cx.new(|cx| VoiceMenu::new(voice.clone(), kept, window, cx));
    ui::popover(at, Anchor::BottomLeft, menu, window, cx);
}

/// How someone plays here: their volume, and a mute for this side only.
struct PersonMenu {
    session: Arc<NativeSession>,
    uid: String,
    name: String,
    volume: PersonVolume,
    slider: Entity<SliderState>,
}

impl PersonMenu {
    fn apply(&self, save: bool) {
        let (session, uid, volume) = (self.session.clone(), self.uid.clone(), self.volume);
        ui::fire(async move {
            session.voice().set_person_volume(&uid, volume).await;
            if save {
                save_listening(&session);
            }
        });
    }
}

impl Render for PersonMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(280.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(14.))
            .child(div().truncate().text_size(fs(14.)).font_weight(style::BLACK).child(readable(self.name.clone())))
            .child(heading("voice_person.volume"))
            .child(volume_row(&self.slider, "voice_person.volume", cx))
            .child(Checkbox::new("mute-person").label(t("voice_person.mute")).checked(self.volume.muted).on_change(
                cx.listener(|this, on: &bool, _, cx| {
                    this.volume.muted = *on;
                    this.apply(true);
                    cx.notify();
                }),
            ))
    }
}

pub fn person(
    session: &Arc<NativeSession>,
    uid: &str,
    name: &str,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let volume = session.voice().listening().people.get(uid).copied().unwrap_or_default();
    let menu = cx.new(|cx| PersonMenu {
        session: session.clone(),
        uid: uid.to_owned(),
        name: name.to_owned(),
        volume,
        slider: slider(volume.volume, window, cx, |this: &mut PersonMenu, volume, released, _| {
            this.volume.volume = volume;
            this.apply(released);
        }),
    });
    ui::popover(at, Anchor::TopLeft, menu, window, cx);
}

const HEIGHTS: [u32; 3] = [720, 1080, 1440];
const RATES: [u32; 3] = [15, 30, 60];

enum Sources {
    Loading,
    /// The system picks through Wayland's portal.
    Portal,
    Failed,
    Listed(Vec<ScreenSource>),
}

type Share = Rc<dyn Fn(Option<String>, ScreenQuality, bool, &mut Window, &mut App)>;

struct SharePicker {
    voice: VoiceController,
    sources: Sources,
    kind: ScreenKind,
    chosen: Option<String>,
    other_tab: Option<String>,
    minimize: Option<bool>,
    height: Entity<SelectState<Vec<&'static str>>>,
    rate: Entity<SelectState<Vec<&'static str>>>,
    share: Share,
}

impl SharePicker {
    fn listed(&mut self, sources: Vec<ScreenSource>) {
        // The first screen stands chosen until another is picked.
        self.chosen = sources.iter().find(|s| s.kind == ScreenKind::Screen).map(|s| s.id.clone());
        if self.chosen.is_none() {
            self.kind = ScreenKind::Window;
        }
        self.sources = Sources::Listed(sources);
    }

    /// Something is chosen, or the system will ask.
    fn ready(&self) -> bool {
        matches!(self.sources, Sources::Portal) || self.chosen.is_some()
    }

    fn quality(&self, cx: &App) -> ScreenQuality {
        let at = |select: &Entity<SelectState<Vec<&'static str>>>, or: usize| {
            select.read(cx).selected_index(cx).map_or(or, |at| at.row).min(2)
        };
        ScreenQuality { height: HEIGHTS[at(&self.height, 1)], fps: RATES[at(&self.rate, 0)] }
    }

    fn tab(&self, kind: ScreenKind, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, key, name) = match kind {
            ScreenKind::Screen => ("share-screens", "voice_share.screens", IconName::Monitor),
            ScreenKind::Window => ("share-windows", "voice_share.windows", IconName::AppWindow),
        };
        let on = self.kind == kind;
        div()
            .id(id)
            .pressable(Role::Tab)
            .aria_label(t(key))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(14.))
            .py(px(6.))
            .rounded_full()
            .cursor_pointer()
            .text_size(fs(14.))
            .font_weight(style::BOLD)
            .when(on, |tab| tab.bg(rgb(style::BORDER)))
            .when(!on, |tab| tab.text_color(rgb(style::MUTED)).hover(|tab| tab.bg(rgb(style::RAISED))))
            .child(icon(name).size(px(16.)))
            .child(readable(t(key)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.kind != kind {
                    this.kind = kind;
                    std::mem::swap(&mut this.chosen, &mut this.other_tab);
                }
                cx.notify();
            }))
    }

    /// A screen or a window: its thumbnail (when it has one) and its name.
    fn source(
        &self,
        source: &ScreenSource,
        number: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (title, name) = match source.kind {
            ScreenKind::Screen => (tf("voice_share.screen_n", &[("n", &number.to_string())]), IconName::Monitor),
            ScreenKind::Window => (source.title.clone(), IconName::AppWindow),
        };
        let chosen = self.chosen.as_deref() == Some(source.id.as_str());
        let id = source.id.clone();
        div()
            .id(SharedString::from(format!("source-{}", source.id)))
            .pressable(Role::Button)
            .aria_label(title.clone())
            .w(px(224.))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .rounded(px(12.))
            .border_2()
            .border_color(if chosen { rgb(style::CYAN).into() } else { transparent_black() })
            .cursor_pointer()
            .hover(|card| card.bg(rgb(style::RAISED)))
            .child(
                div()
                    .relative()
                    .h(px(117.))
                    .overflow_hidden()
                    .rounded(px(10.))
                    .bg(rgb(style::WINDOW))
                    // Clear until the thumbnail comes: the icon shows through.
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(name).size(px(32.)).text_color(rgb(style::MUTED))),
                    )
                    .child(div().absolute().inset_0().child(video(
                        &self.voice,
                        &thumbnail(&source.id),
                        VideoSource::Screen,
                        false,
                        window,
                        cx,
                    ))),
            )
            .child(div().truncate().text_center().text_size(fs(13.)).child(readable(title.clone())))
            .tooltip(tip(title))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.chosen = Some(id.clone());
                cx.notify();
            }))
    }
}

impl Render for SharePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hint = |key: &str| {
            div()
                .h(px(120.))
                .px(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(fs(14.))
                .text_color(rgb(style::MUTED))
                .child(readable(t(key)))
                .into_any_element()
        };
        let body = match &self.sources {
            Sources::Loading => hint("voice_share.loading"),
            Sources::Portal => hint("voice_share.portal"),
            Sources::Failed => hint("voice_share.none"),
            Sources::Listed(all) => {
                let kinds: Vec<ScreenKind> = [ScreenKind::Screen, ScreenKind::Window]
                    .into_iter()
                    .filter(|kind| all.iter().any(|s| s.kind == *kind))
                    .collect();
                let mine: Vec<ScreenSource> = all.iter().filter(|s| s.kind == self.kind).cloned().collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .gap(px(6.))
                            .children(kinds.into_iter().map(|kind| self.tab(kind, cx)).collect::<Vec<_>>()),
                    )
                    .child(
                        div().id("sources").h(px(330.)).overflow_y_scroll().child(
                            div().flex().flex_wrap().gap(px(8.)).children(
                                mine.iter()
                                    .enumerate()
                                    .map(|(at, source)| self.source(source, at + 1, window, cx))
                                    .collect::<Vec<_>>(),
                            ),
                        ),
                    )
                    .into_any_element()
            }
        };
        let label = |key: &str| div().text_size(fs(14.)).child(readable(t(key)));
        let minimize = match &self.sources {
            Sources::Listed(_) => rv_desktop::voice::minimize_choice(self.voice.is_external_call(), Some(self.kind)),
            Sources::Portal => rv_desktop::voice::minimize_choice(self.voice.is_external_call(), None),
            _ => None,
        }
        .map(|default| self.minimize.unwrap_or(default));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .min_h_0()
            .child(body)
            .when_some(minimize, |content, checked| {
                content.child(
                    Checkbox::new("minimize-call").label(t("call.minimize_share")).checked(checked).on_change(
                        cx.listener(|this, checked: &bool, _, cx| {
                            this.minimize = Some(*checked);
                            cx.notify();
                        }),
                    ),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(label("voice_share.resolution"))
                    .child(
                        div()
                            .w(px(110.))
                            .child(Select::new(&self.height).accessibility_label(t("voice_share.resolution"))),
                    )
                    .child(label("voice_share.fps"))
                    .child(div().w(px(84.)).child(Select::new(&self.rate).accessibility_label(t("voice_share.fps"))))
                    .child(div().flex_1())
                    .child(
                        Button::new("share").primary().label(t("voice_share.start")).disabled(!self.ready()).on_click(
                            cx.listener(move |this, _, window, cx| {
                                let quality = this.quality(cx);
                                save_share_quality(quality);
                                window.close_dialog(cx);
                                (this.share.clone())(
                                    this.chosen.clone(),
                                    quality,
                                    minimize.unwrap_or(false),
                                    window,
                                    cx,
                                );
                            }),
                        ),
                    ),
            )
    }
}

/// What to share: the screens and the windows with their thumbnails, and the
/// quality.
pub fn share_picker(
    voice: &VoiceController,
    share: impl Fn(Option<String>, ScreenQuality, bool, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> DialogId {
    let picker = cx.new(|cx| {
        let quality = share_quality();
        let mut select = |items: Vec<&'static str>, at: usize| {
            cx.new(|cx| SelectState::new(items, Some(IndexPath::new(at)), window, cx))
        };
        let height =
            select(vec!["720p", "1080p", "1440p"], HEIGHTS.iter().position(|h| *h == quality.height).unwrap_or(1));
        let rate = select(vec!["15", "30", "60"], RATES.iter().position(|r| *r == quality.fps).unwrap_or(0));
        let lister = voice.clone();
        cx.work(async move { lister.screens().await }, |this: &mut SharePicker, sources, cx| {
            match sources {
                Ok(sources) if sources.is_empty() => this.sources = Sources::Portal,
                Ok(sources) => this.listed(sources),
                Err(_) => this.sources = Sources::Failed,
            }
            cx.notify();
        });
        SharePicker {
            voice: voice.clone(),
            sources: Sources::Loading,
            kind: ScreenKind::Screen,
            chosen: None,
            other_tab: None,
            minimize: None,
            height,
            rate,
            share: Rc::new(share),
        }
    });
    ui::dialog(t("voice_share.title"), 760., picker, window, cx)
}
