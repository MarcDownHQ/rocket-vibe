//! A call carried natively by the voice sidecar (rv-call's signalling for
//! Jitsi Meet or a Slack huddle's Chime, libwebrtc's media), in a window built
//! from the Vibez voice page's parts. A call the sidecar cannot join falls back
//! to the meeting's page; a call lost on the way shows "Reconnecting…" while
//! the sidecar joins again, and one that ends stays on screen with the reason.

mod transfer;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::{Selectable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::session::Session;
use rv_core::teams_call::WindowCall;
use rv_core::voice::{
    ConnectionState, HoldAction, NativeCall, ScreenQuality, Snapshot, TransferAction, VoiceController,
};
use rv_core::whatsapp_session::{WaSession, WaTarget};
use rv_desktop::i18n::{t, tf};
use rv_desktop::on_tokio;
use rv_desktop::sounds::{self, Player, Sound};
use rv_desktop::voice::{Occupant, ShareStrip, call_people, call_status, end_reason, hold_music, video_identity};

use crate::assets::icon;
use crate::call_chat::Pane;
use crate::call_parts::{self, Control, OnControl, Tile, controls};
use crate::style::{self, Sans, fs, readable};
use crate::tile_grid::{self, tile_grid};
use crate::title_bar::{self, titled};
use crate::ui::{self, PopupLayer, Tasks, Then};
use crate::voice_menu;

/// The room of the chat beside the call, and what the window grows by for it.
const CHAT: f32 = 360.;

type Lookup = Box<dyn Fn(&str) -> Option<String>>;

/// Names the people of a call whose provider sends only their ids (a Slack
/// huddle): `lookup` from what is known, `fetch` to learn the others.
pub struct Names {
    lookup: Lookup,
    fetch: Box<dyn Fn(Vec<String>)>,
    asked: RefCell<HashSet<String>>,
}

impl Names {
    pub fn none() -> Self {
        Self::new(|_| None, |_| {})
    }

    pub fn new(lookup: impl Fn(&str) -> Option<String> + 'static, fetch: impl Fn(Vec<String>) + 'static) -> Self {
        Names { lookup: Box::new(lookup), fetch: Box::new(fetch), asked: RefCell::default() }
    }

    fn name(&self, identity: &str) -> Option<String> {
        let name = (self.lookup)(identity);
        if name.is_none() && self.asked.borrow_mut().insert(identity.to_owned()) {
            (self.fetch)(vec![identity.to_owned()]);
        }
        name
    }
}

/// What the window joins.
pub enum Call {
    /// The sidecar speaks the provider's signalling itself.
    Sidecar(NativeCall),
    /// This account speaks it and the sidecar carries the media (Teams).
    Teams(WindowCall),
    /// The WhatsApp engine speaks it and carries the media; the sidecar its audio.
    WhatsApp(Arc<WaSession>, WaTarget),
}

impl Call {
    fn outgoing(&self) -> bool {
        match self {
            Call::Teams(teams) => teams.outgoing(),
            Call::WhatsApp(_, target) => matches!(target, WaTarget::Outgoing(_) | WaTarget::Group { .. }),
            _ => false,
        }
    }

    async fn join(self, voice: VoiceController, attempt: rv_core::voice::Attempt, label: String) -> Result<(), String> {
        match self {
            Call::Sidecar(call) => voice.connect_native(&label, &call).await.map_err(|e| e.to_string()),
            Call::Teams(teams) => {
                teams.place(&voice, attempt, &label).await;
                Ok(())
            }
            Call::WhatsApp(session, target) => session.carry_call(&voice, target, &label).await,
        }
    }
}

pub struct Opening {
    call: Call,
    title: String,
    names: Names,
    chat: Option<(Arc<Session>, String)>,
    fallback: Then,
    closed: Option<Then>,
}

impl Opening {
    pub fn teams(call: WindowCall, title: &str) -> Self {
        let chat = call.chat();
        Self { chat, ..Self::new(Call::Teams(call), title, |_| {}) }
    }

    /// `fallback` opens the meeting's page instead when the sidecar is missing
    /// or could not join.
    pub fn new(call: Call, title: &str, fallback: impl FnOnce(&mut App) + 'static) -> Self {
        Opening {
            call,
            title: title.to_owned(),
            names: Names::none(),
            chat: None,
            fallback: Box::new(fallback),
            closed: None,
        }
    }

    pub fn names(mut self, names: Names) -> Self {
        self.names = names;
        self
    }

    /// The chat of the call's room beside the call, behind a button.
    pub fn chat(mut self, session: &Arc<Session>, rid: Option<String>) -> Self {
        self.chat = rid.map(|rid| (session.clone(), rid));
        self
    }

    /// Run once the window closed, unless the call went to the fallback.
    pub fn closed(mut self, closed: impl FnOnce(&mut App) + 'static) -> Self {
        self.closed = Some(Box::new(closed));
        self
    }

    pub fn open(self, cx: &mut App) {
        if !matches!(self.call, Call::Teams(_)) && !rv_core::voice::available() {
            return (self.fallback)(cx);
        }
        let bounds = Bounds::centered(None, size(px(720.), px(600.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(360.), px(300.))),
            titlebar: title_bar::options(tf("call.native_title", &[("room", &self.title)])),
            app_owns_titlebar_drag: title_bar::OWNS_DRAG,
            app_id: Some(rv_desktop::APP_ID.to_owned()),
            // The video goes on behind another window.
            inactive_frame_interval: None,
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            let view = cx.new(|cx| CallView::new(self, window, cx));
            let closing = view.downgrade();
            window.on_window_should_close(cx, move |_, cx| {
                let _ = closing.update(cx, |view, cx| view.leave(cx));
                true
            });
            view
        })
        .detach();
    }
}

struct CallView {
    voice: VoiceController,
    title: String,
    names: Names,
    snapshot: Snapshot,
    people: Vec<Occupant>,
    connected_at: Option<Instant>,
    closed: bool,
    /// Why it ended.
    ended: Option<String>,
    teams: Option<WindowCall>,
    transfer: Option<Entity<transfer::Picker>>,
    fallback: Option<Then>,
    on_closed: Option<Then>,
    /// Played while the other side rings, until this instant at most.
    ringback: Option<Player>,
    ringing_until: Instant,
    held: Option<Player>,
    /// Answered when someone comes (WhatsApp), not when the media connects.
    wait_for_peer: bool,
    /// A two-person call rings back, then ends with the other person: no hold music.
    two: bool,
    chat: Option<(Arc<Session>, String)>,
    pane: Option<Entity<Pane>>,
    pane_shown: bool,
    popups: Entity<PopupLayer>,
    /// What to share, being chosen.
    picker: Option<DialogId>,
    share_window: Rc<rv_desktop::voice::ShareWindow>,
    _following: Task<()>,
}

impl CallView {
    fn new(opening: Opening, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Opening { call, title, names, chat, fallback, closed } = opening;
        let voice = VoiceController::new();
        let wait_for_peer = matches!(call, Call::WhatsApp(..));
        let outgoing = call.outgoing();
        let mut changes = voice.changes();
        let following = cx.spawn_in(window, async move |this: WeakEntity<Self>, cx| {
            loop {
                if !this.update_in(cx, |this, window, cx| this.look(window, cx)).unwrap_or(false) {
                    return;
                }
                // The call's length ticks every second.
                let tick = cx.background_executor().timer(Duration::from_secs(1));
                tokio::select! {
                    _ = changes.recv() => while changes.try_recv().is_ok() {},
                    () = tick => {}
                }
            }
        });
        let teams = match &call {
            Call::Teams(teams) => Some(teams.clone()),
            _ => None,
        };
        let join = on_tokio(call.join(voice.clone(), voice.attempt(), title.clone()));
        cx.spawn_in(window, async move |this: WeakEntity<Self>, cx| {
            if let Err(error) = join.await {
                eprintln!("Native call not joined ({error}), opening the meeting's page");
                let _ = this.update_in(cx, |this, window, cx| this.fall_back(window, cx));
            }
        })
        .detach();
        CallView {
            voice,
            title,
            names,
            snapshot: Snapshot::default(),
            people: Vec::new(),
            connected_at: None,
            closed: false,
            ended: None,
            teams,
            transfer: None,
            fallback: Some(fallback),
            on_closed: closed,
            ringback: (outgoing && wait_for_peer).then(|| sounds::looped(Sound::Ringback)).flatten(),
            ringing_until: Instant::now() + Duration::from_secs(90),
            held: None,
            wait_for_peer,
            two: outgoing || wait_for_peer,
            chat,
            pane: None,
            pane_shown: false,
            popups: PopupLayer::new(window, cx),
            picker: None,
            share_window: Rc::default(),
            _following: following,
        }
    }

    /// The meeting's page instead of a call never joined.
    fn fall_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        self.on_closed = None;
        if let Some(fallback) = self.fallback.take() {
            cx.defer(fallback);
        }
        self.close(window, cx);
    }

    fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closed || self.ended.is_none() {
            return;
        }
        let Some(call) = self.teams.as_ref().and_then(WindowCall::retry) else { return };
        let mut next = Self::new(Opening::teams(call, &self.title), window, cx);
        next.pane = self.pane.take();
        next.pane_shown = self.pane_shown;
        let old = std::mem::replace(self, next);
        ui::fire(async move { old.voice.disconnect().await });
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(cx);
        window.remove_window();
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        (self.ringback, self.held) = (None, None);
        crate::call_full::close(cx);
        let voice = self.voice.clone();
        ui::fire(async move { voice.disconnect().await });
        if let Some(closed) = self.on_closed.take() {
            cx.defer(closed);
        }
    }

    /// What the call is now; false once there is nothing more to follow.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.closed {
            return false;
        }
        if self.chat.is_none() {
            self.chat = self.teams.as_ref().and_then(WindowCall::chat);
        }
        let snapshot = self.voice.snapshot();
        if snapshot.transfer_peer() != self.snapshot.transfer_peer() {
            self.transfer = snapshot.transfer_peer().zip(self.teams.clone()).map(|(peer, call)| {
                cx.new(|cx| transfer::Picker::new(call, self.voice.clone(), peer.to_owned(), window, cx))
            });
        }
        if self.share_window.restore(&snapshot) {
            window.activate_window();
        }
        let connected = snapshot.state == ConnectionState::Connected;
        let answered = self.wait_for_peer && snapshot.participants.iter().any(|p| !p.local);
        if answered || snapshot.ended.is_some() || Instant::now() >= self.ringing_until {
            self.ringback = None;
        } else if self.two && !self.wait_for_peer && snapshot.ringing() != self.ringback.is_some() {
            self.ringback = snapshot.ringing().then(|| sounds::looped(Sound::Ringback)).flatten();
        }
        let hold = snapshot.hold_music(self.two || self.ringback.is_some(), hold_music());
        if hold != self.held.is_some() {
            self.held = hold.then(|| sounds::looped(Sound::HoldMusic)).flatten();
        }
        cx.notify();
        if let Some(ended) = &snapshot.ended {
            if ended.use_meeting_page(self.teams.is_some(), self.connected_at.is_some()) {
                self.fall_back(window, cx);
            } else {
                self.ended = Some(
                    snapshot.transfer_label().unwrap_or_else(|| tf("call.ended", &[("reason", &end_reason(ended))])),
                );
                self.snapshot = snapshot;
                ui::close_popup(window, cx);
                if let Some(picker) = self.picker.take() {
                    window.close_dialog_by_id(picker, cx);
                }
            }
            return false;
        }
        if connected {
            self.connected_at.get_or_insert_with(Instant::now);
        }
        self.people = call_people(&snapshot, |id| self.names.name(id));
        self.snapshot = snapshot;
        true
    }

    fn press(&mut self, control: Control, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        match control {
            Control::Leave => self.close(window, cx),
            Control::Menu => voice_menu::open(&self.voice, None, at, window, cx),
            Control::Screen if self.voice.snapshot().sharing => {
                let voice = self.voice.clone();
                ui::fire(async move { voice.stop_screen_share().await });
            }
            Control::Screen => {
                let voice = self.voice.clone();
                let share_window = self.share_window.clone();
                let share = move |source: Option<String>,
                                  quality: ScreenQuality,
                                  minimize: bool,
                                  window: &mut Window,
                                  cx: &mut App| {
                    let presenter = voice.screen_presenter();
                    let (voice, share_window) = (voice.clone(), share_window.clone());
                    let start = move |presenter, window: &mut Window| {
                        let Some(request) = voice.prepare_screen_share(source.clone(), Some(quality), presenter) else {
                            return;
                        };
                        share_window.starting(minimize);
                        if minimize {
                            window.minimize_window();
                        }
                        ui::fire(request);
                    };
                    let Some(presenter) = presenter else { return start(None, window) };
                    ui::confirm(
                        t("call.take_over"),
                        t("call.replace_screen"),
                        t("call.share_instead"),
                        false,
                        move |window, _| start(Some(presenter.clone()), window),
                        window,
                        cx,
                    );
                };
                self.picker = Some(voice_menu::share_picker(&self.voice, share, window, cx));
            }
            _ => call_parts::toggle(&self.voice, control),
        }
    }

    fn toggle_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((session, rid)) = self.chat.clone() else { return };
        self.pane_shown = !self.pane_shown;
        if self.pane.is_none() {
            self.pane = Some(cx.new(|cx| Pane::new(&session, &rid, window, cx)));
        }
        let now = window.viewport_size();
        let width = now.width + px(if self.pane_shown { CHAT } else { -CHAT });
        window.resize(size(width.max(px(480.)), now.height));
        cx.notify();
    }

    fn tiles(&self) -> Div {
        div().min_h_0().child(tile_grid(self.people.iter().map(|who| self.tile(who)).collect()))
    }

    fn tile(&self, who: &Occupant) -> tile_grid::Tile {
        let (voice, who) = (self.voice.clone(), who.clone());
        let speaking = self.snapshot.participants.iter().any(|p| p.identity == who.uid && p.speaking);
        Box::new(move |window, cx| {
            let camera = who.camera.then(|| video_identity(&who));
            let tile = Tile { voice: &voice, who: &who, camera, photo: None, speaking, you: false };
            call_parts::person_tile(tile, window, cx).into_any_element()
        })
    }
}

impl Render for CallView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.ended.is_none() && self.snapshot.state == ConnectionState::Connected;
        let status = self.ended.clone().unwrap_or_else(|| call_status(&self.snapshot, self.connected_at));
        let view = cx.weak_entity();
        let on: OnControl = Rc::new(move |control, at, window, cx| {
            let _ = view.update(cx, |view, cx| view.press(control, at, window, cx));
        });
        let (camera, screen) = self.snapshot.call_controls();
        let mut shown = vec![Control::Microphone, Control::Menu, Control::Deafen];
        shown.extend(camera.then_some(Control::Camera));
        shown.extend(screen.then_some(Control::Screen));
        let mut hold_buttons: Vec<_> = [HoldAction::Hold, HoldAction::Resume, HoldAction::Back]
            .into_iter()
            .enumerate()
            .filter_map(|(index, action)| {
                let label = self.snapshot.hold_button(action)?;
                let voice = self.voice.clone();
                Some(
                    Button::new(("teams-hold", index))
                        .h(px(36.))
                        .px(px(14.))
                        .label(label)
                        .on_click(move |_, _, _| voice.hold_action(action)),
                )
            })
            .collect();
        if let Some(label) = self.snapshot.transfer_button() {
            let voice = self.voice.clone();
            hold_buttons.push(
                Button::new("choose-transfer")
                    .h(px(36.))
                    .px(px(14.))
                    .label(label)
                    .on_click(move |_, _, _| voice.transfer_action(TransferAction::Choose)),
            );
        }
        if self.snapshot.can_cancel_transfer() {
            let voice = self.voice.clone();
            hold_buttons.push(
                Button::new("cancel-transfer")
                    .h(px(36.))
                    .px(px(14.))
                    .label(t("voice.cancel"))
                    .on_click(move |_, _, _| voice.transfer_action(TransferAction::Cancel)),
            );
        }
        let cancelling = self.teams.is_some() && self.connected_at.is_none();
        if !cancelling {
            shown.push(Control::Leave);
        }
        // Someone else's screen before this side's own, which it sees anyway.
        let sharer = self
            .people
            .iter()
            .find(|o| o.screen && !o.local)
            .or_else(|| self.people.iter().find(|o| o.screen))
            .map(|o| (video_identity(o), o.screen_waiting()));
        let heading = div()
            .relative()
            .flex_none()
            .h(px(34.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .px(px(44.))
            .child(icon(IconName::Phone).size(px(16.)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(style::DISPLAY)
                    .font_weight(style::BOLD)
                    .text_size(fs(17.))
                    .child(readable(self.title.clone())),
            )
            .when(self.chat.is_some(), |row| {
                row.child(
                    div().absolute().right_0().child(
                        ui::icon_button("call-chat", IconName::MessageSquare, t("voice_session.open_chat"))
                            .selected(self.pane_shown)
                            .on_click(cx.listener(|this, _, window, cx| this.toggle_chat(window, cx))),
                    ),
                )
            });
        let status = div()
            .flex_none()
            .text_center()
            .text_size(fs(14.))
            .font_weight(style::BOLD)
            .text_color(rgb(if connected { style::ONLINE } else { style::AWAY }))
            .child(readable(status));
        let finished_teams = self.teams.is_some() && self.ended.is_some();
        let retry = self.teams.as_ref().filter(|_| self.snapshot.call_transfer.is_none());
        let column = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .px(px(18.))
            .pt(px(12.))
            .pb(px(18.))
            .child(heading)
            .when(finished_teams, |column| column.child(div().flex_1()))
            .child(status)
            .children(ShareStrip::of(&self.snapshot).filter(|_| self.ended.is_none()).map(|strip| {
                let (voice, live) = (self.voice.clone(), strip.live);
                call_parts::share_strip(&strip, move |_, _, _| {
                    let voice = voice.clone();
                    if live {
                        ui::fire(async move { voice.stop_screen_share().await });
                    } else {
                        voice.dismiss_share_notice();
                    }
                })
            }))
            .when_some(self.teams.as_ref().and_then(|_| self.snapshot.screen_sound_action()), |column, label| {
                let voice = self.voice.clone();
                column.child(
                    div().flex().justify_center().child(
                        Button::new("teams-screen-sound")
                            .label(label)
                            .selected(self.snapshot.screen_sound)
                            .on_click(move |_, _, _| voice.toggle_screen_sound()),
                    ),
                )
            })
            .map(|column| match (&self.ended, sharer) {
                (Some(_), _) => column.when(!finished_teams, |column| column.child(div().flex_1())).child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .justify_center()
                        .when_some(retry.and_then(WindowCall::retry), |row, call| {
                            row.child(
                                Button::new("retry-teams")
                                    .h(px(36.))
                                    .px(px(16.))
                                    .primary()
                                    .label(t(call.retry_label()))
                                    .on_click(cx.listener(|this, _, window, cx| this.retry(window, cx))),
                            )
                        })
                        .when_some(retry.cloned().filter(|call| call.chat().is_some()), |row, call| {
                            row.child(
                                Button::new("open-teams").h(px(36.)).px(px(12.)).label(t("call.open_teams")).on_click(
                                    cx.listener(move |_, _, window, cx| {
                                        let call = call.clone();
                                        cx.work_in(window, async move { call.link().await }, |_, url, _, cx| {
                                            if let Some(url) = url {
                                                crate::links::open_uri(&url, cx);
                                            }
                                        });
                                    }),
                                ),
                            )
                        })
                        .child(
                            Button::new("close-call")
                                .when(finished_teams, |button| button.h(px(36.)).px(px(12.)))
                                .label(t("call.close"))
                                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                        ),
                ),
                (None, _) if self.transfer.is_some() => column.children(self.transfer.clone()),
                (None, Some((identity, waiting))) => column
                    .child(call_parts::stage(&self.voice, &identity, None, waiting, true, window, cx))
                    .child(self.tiles().flex_none().h(px(140.))),
                (None, None) => column.child(self.tiles().flex_1()),
            })
            .when(finished_teams, |column| column.child(div().flex_1()))
            .when(self.ended.is_none() && !hold_buttons.is_empty(), |column| {
                column.child(div().flex_none().flex().flex_wrap().justify_center().gap(px(8.)).children(hold_buttons))
            })
            .when(self.ended.is_none(), |column| {
                column.child(controls("call", &self.snapshot, &shown, true, on).justify_center().when(
                    cancelling,
                    |bar| {
                        bar.child(
                            Button::new("cancel-call")
                                .h(px(36.))
                                .px(px(12.))
                                .label(t("voice.cancel"))
                                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                        )
                    },
                ))
            });
        let content = div()
            .size_full()
            .relative()
            .flex()
            .bg(rgb(style::WINDOW))
            .text_color(rgb(style::TITLE))
            .sans()
            .child(column)
            .children(self.pane.clone().filter(|_| self.pane_shown))
            .child(self.popups.clone());
        let view = cx.weak_entity();
        let leave = move |_: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |view, cx| view.leave(cx));
            true
        };
        titled(tf("call.native_title", &[("room", &self.title)]), leave, content, window)
    }
}
