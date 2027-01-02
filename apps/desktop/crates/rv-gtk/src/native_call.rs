//! A call carried natively by the voice sidecar (rv-call's signalling for
//! Jitsi Meet or a Slack huddle's Chime, libwebrtc's media), in a window built from the Vibez voice
//! page's parts: the room's name and the call's state, a tile per person with
//! the speaking ring, and the same control bar (microphone and its device menu,
//! deafen, camera and screen where the provider takes them, hang up): a
//! camera fills its person's tile, a shared screen takes the window's stage
//! above the people. A call the sidecar cannot join falls back to
//! the meeting's page; a call lost on the way shows "Reconnecting…" while the
//! sidecar joins again, and one that ends stays on screen with the reason.

mod transfer;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use adw::prelude::*;
use gtk::glib;
use rv_core::session::Session;
use rv_core::teams_call::WindowCall;
use rv_core::voice::{ConnectionState, HoldAction, NativeCall, Snapshot, TransferAction, VideoSource, VoiceController};
use rv_desktop::voice::{Occupant, ShareStrip, call_people, call_status, end_reason, hold_music, video_identity};

use crate::chat::voice::{
    ShareLine, avatar_card, avatar_frame, card, controls, expand_video, following_view, name_tag, share_picker,
    video_view, waiting_for,
};
use crate::i18n::{t, tf};
use crate::on_tokio;
use crate::tile_grid::TileGrid;
use crate::widgets::{self, TileSize};

type Lookup = Rc<dyn Fn(&str) -> Option<String>>;

/// Names the people of a call whose provider sends only their ids (a Slack
/// huddle): `lookup` from what is known, `fetch` to learn the others.
#[derive(Clone)]
pub struct Names {
    lookup: Lookup,
    fetch: Rc<dyn Fn(Vec<String>)>,
    asked: Rc<RefCell<std::collections::HashSet<String>>>,
}

impl Names {
    pub fn none() -> Self {
        Self::new(|_| None, |_| {})
    }

    pub fn new(lookup: impl Fn(&str) -> Option<String> + 'static, fetch: impl Fn(Vec<String>) + 'static) -> Self {
        Names { lookup: Rc::new(lookup), fetch: Rc::new(fetch), asked: Rc::default() }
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
    WhatsApp(std::sync::Arc<rv_core::whatsapp_session::WaSession>, rv_core::whatsapp_session::WaTarget),
}

/// The window of a call opened, and the session it shows.
pub struct Opened {
    pub window: adw::Window,
    pub voice: VoiceController,
    header: adw::HeaderBar,
    side: gtk::Box,
}

impl Opened {
    /// The chat of the call's room beside the call, behind a header button.
    pub fn chat(&self, session: std::sync::Arc<Session>, rid: &str) {
        let toggle = gtk::ToggleButton::builder()
            .icon_name("chat-message-new-symbolic")
            .tooltip_text(t("voice_session.open_chat"))
            .build();
        self.header.pack_end(&toggle);
        let (side, window, rid) = (self.side.clone(), self.window.downgrade(), rid.to_owned());
        toggle.connect_toggled(move |toggle| {
            let on = toggle.is_active();
            if on && side.first_child().is_none() {
                side.append(&gtk::Separator::new(gtk::Orientation::Vertical));
                side.append(&crate::call_chat::pane(session.clone(), &rid));
            }
            side.set_visible(on);
            if let Some(window) = window.upgrade() {
                let width = window.width() + if on { 360 } else { -360 };
                window.set_default_size(width.max(480), window.height());
            }
        });
    }
}

pub fn open_teams(call: WindowCall, title: &str) {
    open(Call::Teams(call), title, Names::none(), || {});
}

/// Opens the call; `fallback` opens the meeting's page instead when the
/// sidecar is missing or could not join.
pub fn open(call: Call, title: &str, names: Names, fallback: impl Fn() + 'static) -> Option<Opened> {
    if !matches!(call, Call::Teams(_)) && !rv_core::voice::available() {
        fallback();
        return None;
    }
    let window = adw::Window::builder()
        .title(tf("call.native_title", &[("room", title)]))
        .default_width(720)
        .default_height(600)
        .build();
    crate::style::watch_window(&window);
    Some(show(window, call, title, names, Rc::new(fallback)))
}

fn show(window: adw::Window, call: Call, title: &str, names: Names, fallback: Rc<dyn Fn()>) -> Opened {
    let wait_for_peer = matches!(&call, Call::WhatsApp(..));
    let outgoing = match &call {
        Call::Teams(teams) => teams.outgoing(),
        Call::WhatsApp(
            _,
            rv_core::whatsapp_session::WaTarget::Outgoing(_) | rv_core::whatsapp_session::WaTarget::Group { .. },
        ) => true,
        _ => false,
    };
    let teams = match &call {
        Call::Teams(teams) => Some(teams.clone()),
        _ => None,
    };
    let voice = VoiceController::new();
    let room = gtk::Label::builder()
        .label(title)
        .css_classes(["room-title"])
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    let heading = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
    heading.append(&gtk::Image::from_icon_name("call-start-symbolic"));
    heading.append(&room);
    let status = gtk::Label::builder()
        .label(t("call.connecting"))
        .wrap(true)
        .justify(gtk::Justification::Center)
        .css_classes(["voice-status"])
        .build();
    let v = voice.clone();
    let share = ShareLine::new(move |live| {
        let v = v.clone();
        if live {
            glib::spawn_future_local(async move { on_tokio(async move { v.stop_screen_share().await }).await });
        } else {
            v.dismiss_share_notice();
        }
    });
    let cards = TileGrid::new();
    cards.set_vexpand(true);
    // The shared screen, when someone shares: the people go below it, smaller.
    let stage = gtk::Box::builder().vexpand(true).visible(false).css_classes(["voice-stage"]).build();
    let bar = controls(&["circular", "voice-control"]);
    for button in [&bar.camera, &bar.screen, &bar.reaction] {
        button.set_visible(false);
    }
    bar.row.set_halign(gtk::Align::Center);
    bar.row.set_spacing(8);
    bar.menu.set_popover(Some(&devices_menu(&voice)));
    let close = gtk::Button::builder().label(t("call.close")).css_classes(["pill"]).build();
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .margin_start(18)
        .margin_end(18)
        .margin_top(12)
        .margin_bottom(18)
        .css_classes(["voice-page"])
        .build();
    column.append(&heading);
    column.append(&status);
    column.append(&share.row);
    let sound = gtk::Button::builder().halign(gtk::Align::Center).css_classes(["pill"]).visible(false).build();
    let v = voice.clone();
    sound.connect_clicked(move |_| v.toggle_screen_sound());
    column.append(&sound);
    let media = gtk::Box::new(gtk::Orientation::Vertical, 14);
    media.append(&stage);
    media.append(&cards);
    column.append(&media);
    let picker = gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(false).build();
    column.append(&picker);
    let mut choosing = None;
    let transfer_call = teams.clone();
    let hold_row = gtk::Box::builder().halign(gtk::Align::Center).spacing(8).visible(false).build();
    let hold_buttons = [HoldAction::Hold, HoldAction::Resume, HoldAction::Back].map(|action| {
        let button = gtk::Button::builder().css_classes(["pill"]).build();
        let voice = voice.clone();
        button.connect_clicked(move |_| voice.hold_action(action));
        hold_row.append(&button);
        (action, button)
    });
    let transfer = gtk::Button::builder().css_classes(["pill"]).build();
    let v = voice.clone();
    transfer.connect_clicked(move |_| v.transfer_action(TransferAction::Choose));
    hold_row.append(&transfer);
    let cancel_transfer = gtk::Button::builder().label(t("voice.cancel")).css_classes(["pill"]).build();
    let v = voice.clone();
    cancel_transfer.connect_clicked(move |_| v.transfer_action(TransferAction::Cancel));
    hold_row.append(&cancel_transfer);
    column.append(&hold_row);
    column.append(&bar.row);
    let cancel = gtk::Button::builder()
        .label(t("voice.cancel"))
        .halign(gtk::Align::Center)
        .css_classes(["pill"])
        .visible(teams.is_some())
        .build();
    bar.leave.set_visible(teams.is_none());
    bar.row.append(&cancel);
    let actions = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).visible(false).build();
    column.append(&actions);
    column.set_hexpand(true);
    let side = gtk::Box::builder().visible(false).build();
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.append(&column);
    body.append(&side);
    let header = adw::HeaderBar::new();
    let page = adw::ToolbarView::new();
    page.add_top_bar(&header);
    page.set_content(Some(&body));
    window.set_content(Some(&page));

    let state = Rc::new(State {
        connected_at: Cell::new(None),
        ever_connected: Cell::new(false),
        closed: Cell::new(false),
        tiles: RefCell::new(Vec::new()),
        shown: RefCell::new(None),
        sharer: Rc::new(RefCell::new(String::new())),
        picker: RefCell::default(),
        share_window: Default::default(),
    });
    let bar = Rc::new(bar);

    let v = voice.clone();
    bar.mic.connect_clicked(move |_| {
        let (v, on) = (v.clone(), !v.snapshot().microphone);
        glib::spawn_future_local(async move { on_tokio(async move { v.set_microphone(on).await }).await });
    });
    let v = voice.clone();
    bar.deafen.connect_clicked(move |_| {
        let (v, on) = (v.clone(), !v.snapshot().deafened);
        glib::spawn_future_local(async move { on_tokio(async move { v.set_deafened(on).await }).await });
    });
    let v = voice.clone();
    bar.camera.connect_clicked(move |_| {
        let (v, on) = (v.clone(), !v.snapshot().camera);
        glib::spawn_future_local(async move { on_tokio(async move { v.set_camera(on).await }).await });
    });
    let (v, s, over) = (voice.clone(), state.clone(), window.downgrade());
    bar.screen.connect_clicked(move |_| {
        if v.snapshot().sharing {
            let v = v.clone();
            glib::spawn_future_local(async move { on_tokio(async move { v.stop_screen_share().await }).await });
            return;
        }
        let Some(window) = over.upgrade() else { return };
        let voice = v.clone();
        let parent = window.downgrade();
        let state = s.clone();
        let picker = share_picker(&v, &window, move |source, quality, minimize| {
            let Some(window) = parent.upgrade() else { return };
            let start = {
                let (voice, state, parent) = (voice.clone(), state.clone(), parent.clone());
                move |presenter| {
                    let Some(window) = parent.upgrade() else { return };
                    let Some(request) = voice.prepare_screen_share(source.clone(), Some(quality), presenter) else {
                        return;
                    };
                    state.share_window.starting(minimize);
                    if minimize {
                        window.minimize();
                    }
                    glib::spawn_future_local(on_tokio(request));
                }
            };
            let Some(presenter) = voice.screen_presenter() else { return start(None) };
            let alert = adw::AlertDialog::builder()
                .heading(t("call.take_over"))
                .body(t("call.replace_screen"))
                .default_response("cancel")
                .close_response("cancel")
                .build();
            alert.add_responses(&[("cancel", t("actions.cancel")), ("share", t("call.share_instead"))]);
            alert.connect_response(Some("share"), move |_, _| start(Some(presenter.clone())));
            widgets::present(&alert, Some(&window));
        });
        s.picker.replace(picker.downgrade());
    });
    for button in [&bar.leave, &close, &cancel] {
        let w = window.downgrade();
        button.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                w.close();
            }
        });
    }
    let (v, s) = (voice.clone(), state.clone());
    let closing = window.connect_close_request(move |_| {
        s.closed.set(true);
        let v = v.clone();
        glib::spawn_future_local(async move { on_tokio(async move { v.disconnect().await }).await });
        glib::Propagation::Proceed
    });

    let retry_button = teams.as_ref().and_then(WindowCall::retry).map(|retry| {
        let button =
            gtk::Button::builder().label(t(retry.retry_label())).css_classes(["pill", "suggested-action"]).build();
        let (w, v, s) = (window.downgrade(), voice.clone(), state.clone());
        let next = RefCell::new(Some((closing, retry, title.to_owned())));
        button.connect_clicked(move |_| {
            let Some(window) = w.upgrade() else { return };
            let Some((closing, retry, label)) = next.take() else { return };
            s.closed.set(true);
            window.disconnect(closing);
            let v = v.clone();
            glib::spawn_future_local(async move { on_tokio(async move { v.disconnect().await }).await });
            show(window, Call::Teams(retry), &label, Names::none(), Rc::new(|| {}));
        });
        actions.append(&button);
        button
    });
    let browser = gtk::Button::builder().label(t("call.open_teams")).css_classes(["pill"]).visible(false).build();
    if let Some(call) = teams.clone() {
        browser.connect_clicked(move |button| {
            let (anchor, call) = (button.downgrade(), call.clone());
            glib::spawn_future_local(async move {
                let url = on_tokio(async move { call.link().await }).await;
                if let (Some(anchor), Some(url)) = (anchor.upgrade(), url) {
                    crate::cards::open_uri(&anchor, &url);
                }
            });
        });
        actions.append(&browser);
    }
    actions.append(&close);

    // The snapshot drives the window; the call's length ticks every second.
    let mut changes = voice.changes();
    let (v, w, s, fb) = (voice.clone(), window.downgrade(), state.clone(), fallback.clone());
    let (cards_ref, status_ref, bar_ref) = (cards.clone(), status.clone(), bar.clone());
    let is_teams = teams.is_some();
    let mut chat = teams;
    let (chat_header, chat_side) = (header.clone(), side.clone());
    let (stage_ref, voice_ref) = (stage.clone(), voice.clone());
    let mut ringback =
        (outgoing && wait_for_peer).then(|| crate::sounds::looped(crate::sounds::Sound::Ringback)).flatten();
    let ringing_since = Instant::now();
    // A two-person call rings back, then ends with the other person: no hold music.
    let two = outgoing || wait_for_peer;
    let mut held: Option<crate::sounds::Player> = None;
    glib::spawn_future_local(async move {
        loop {
            let snapshot = v.snapshot();
            let Some(window) = w.upgrade() else { return };
            if !s.closed.get() && s.share_window.restore(&snapshot) {
                window.unminimize();
            }
            if let Some((session, room)) = chat.as_ref().and_then(WindowCall::chat) {
                let opened = Opened {
                    window: window.clone(),
                    voice: v.clone(),
                    header: chat_header.clone(),
                    side: chat_side.clone(),
                };
                opened.chat(session, &room);
                browser.set_visible(true);
                chat = None;
            }
            let answered = wait_for_peer && snapshot.participants.iter().any(|p| !p.local);
            if s.closed.get() || answered || snapshot.ended.is_some() || ringing_since.elapsed().as_secs() >= 90 {
                ringback.take();
            } else if outgoing && !wait_for_peer && snapshot.ringing() != ringback.is_some() {
                ringback = snapshot.ringing().then(|| crate::sounds::looped(crate::sounds::Sound::Ringback)).flatten();
            }
            let ringing = two || ringback.is_some();
            let hold = !s.closed.get() && snapshot.hold_music(ringing, hold_music());
            if hold != held.is_some() {
                held = hold.then(|| crate::sounds::looped(crate::sounds::Sound::HoldMusic)).flatten();
            }
            if let Some(ended) = &snapshot.ended {
                if !s.closed.get() {
                    if ended.use_meeting_page(is_teams, s.ever_connected.get()) {
                        // Never joined: the meeting's page instead.
                        fb();
                        s.closed.set(true);
                        window.close();
                    } else {
                        // Ended on the way: the reason stays on screen until closed.
                        picker.set_visible(false);
                        if let Some(label) = snapshot.transfer_label() {
                            status_ref.set_label(&label);
                            if let Some(button) = &retry_button {
                                button.set_visible(false);
                            }
                            browser.set_visible(false);
                        } else {
                            status_ref.set_label(&tf("call.ended", &[("reason", &end_reason(ended))]));
                        }
                        status_ref.remove_css_class("connected");
                        if is_teams {
                            cards_ref.set_visible(false);
                            status_ref.set_vexpand(true);
                            status_ref.set_valign(gtk::Align::End);
                            actions.set_vexpand(true);
                            actions.set_valign(gtk::Align::Start);
                        }
                        cards_ref.remove_all();
                        s.tiles.borrow_mut().clear();
                        stage_ref.set_visible(false);
                        if let Some(picker) = s.picker.borrow().upgrade() {
                            picker.force_close();
                        }
                        share.sync(None);
                        sound.set_visible(false);
                        hold_row.set_visible(false);
                        bar_ref.row.set_visible(false);
                        cancel.set_visible(false);
                        actions.set_visible(true);
                    }
                }
                return;
            }
            if snapshot.state == ConnectionState::Connected && !s.ever_connected.get() {
                cancel.set_visible(false);
                bar_ref.leave.set_visible(true);
                s.ever_connected.set(true);
                s.connected_at.set(Some(Instant::now()));
            }
            bar_ref.sync(&snapshot);
            let mut actionable = false;
            for (action, button) in &hold_buttons {
                let label = snapshot.hold_button(*action);
                if let Some(label) = label {
                    actionable = true;
                    button.set_label(label);
                }
                button.set_visible(label.is_some());
            }
            if choosing.as_deref() != snapshot.transfer_peer() {
                choosing = snapshot.transfer_peer().map(str::to_owned);
                if let Some(child) = picker.first_child() {
                    picker.remove(&child);
                }
                if let (Some(peer), Some(call)) = (&choosing, &transfer_call) {
                    picker.append(&transfer::picker(call.clone(), v.clone(), peer.clone()));
                }
                picker.set_visible(choosing.is_some());
                media.set_visible(choosing.is_none());
            }
            if let Some(label) = snapshot.transfer_button() {
                transfer.set_label(label);
            }
            transfer.set_visible(snapshot.transfer_button().is_some());
            cancel_transfer.set_visible(snapshot.can_cancel_transfer());
            hold_row.set_visible(actionable || snapshot.transfer_button().is_some() || snapshot.can_cancel_transfer());
            share.sync(ShareStrip::of(&snapshot));
            if let Some(label) = snapshot.screen_sound_action().filter(|_| is_teams) {
                sound.set_label(label);
                sound.set_visible(true);
            } else {
                sound.set_visible(false);
            }
            let (camera, screen) = snapshot.call_controls();
            bar_ref.camera.set_visible(camera);
            bar_ref.screen.set_visible(screen);
            let people = call_people(&snapshot, |id| names.name(id));
            if s.shown.borrow().as_ref() != Some(&people) {
                render(&voice_ref, &cards_ref, &stage_ref, &s, &people);
                s.shown.replace(Some(people));
            }
            let local = *s.sharer.borrow() == rv_core::voice::LOCAL_PREVIEW;
            if is_teams && local && snapshot.sharing_live() {
                stage_ref.add_css_class("sharing-live");
            } else {
                stage_ref.remove_css_class("sharing-live");
            }
            light(&s, &snapshot);
            status_ref.set_label(&call_status(&snapshot, s.connected_at.get()));
            if snapshot.state == ConnectionState::Connected {
                status_ref.add_css_class("connected");
            } else {
                status_ref.remove_css_class("connected");
            }
            drop(window);
            let _ = glib::future_with_timeout(std::time::Duration::from_secs(1), changes.recv()).await;
        }
    });

    let v = voice.clone();
    let fb = fallback.clone();
    let label = title.to_owned();
    let failed = window.downgrade();
    let failed_state = state.clone();
    let attempt = voice.attempt();
    glib::spawn_future_local(async move {
        let joined = on_tokio(async move {
            match call {
                Call::Sidecar(call) => v.connect_native(&label, &call).await.map_err(|e| e.to_string()),
                Call::Teams(teams) => {
                    teams.place(&v, attempt, &label).await;
                    Ok(())
                }
                Call::WhatsApp(session, target) => session.carry_call(&v, target, &label).await,
            }
        })
        .await;
        if let Err(e) = joined
            && !failed_state.closed.replace(true)
        {
            eprintln!("Native call not joined ({e}), opening the meeting's page");
            if let Some(window) = failed.upgrade() {
                window.close();
            }
            fb();
        }
    });
    window.present();
    Opened { window, voice, header, side }
}

struct State {
    connected_at: Cell<Option<Instant>>,
    ever_connected: Cell<bool>,
    closed: Cell<bool>,
    /// Each person's tile, lit while they speak.
    tiles: RefCell<Vec<(String, gtk::Overlay)>>,
    shown: RefCell<Option<Vec<Occupant>>>,
    /// Whose screen the stage shows.
    sharer: Rc<RefCell<String>>,
    /// What to share, being chosen.
    picker: RefCell<glib::WeakRef<adw::Dialog>>,
    share_window: rv_desktop::voice::ShareWindow,
}

fn render(voice: &VoiceController, cards: &TileGrid, stage: &gtk::Box, state: &State, people: &[Occupant]) {
    cards.remove_all();
    let mut tiles = state.tiles.borrow_mut();
    tiles.clear();
    // Someone else's screen before this side's own, which it sees anyway.
    let sharer = people.iter().find(|o| o.screen && !o.local).or_else(|| people.iter().find(|o| o.screen));
    match sharer {
        Some(sharer) => {
            let identity = video_identity(sharer);
            if stage.first_child().is_none() || *state.sharer.borrow() != identity {
                state.sharer.replace(identity);
                while let Some(child) = stage.first_child() {
                    stage.remove(&child);
                }
                let picture =
                    following_view(voice, state.sharer.clone(), VideoSource::Screen, gtk::ContentFit::Contain);
                picture.set_hexpand(true);
                let screen = gtk::Overlay::builder().hexpand(true).vexpand(true).build();
                screen.set_child(Some(&picture));
                screen.add_overlay(&waiting_for(&picture, sharer.screen_waiting().as_deref()));
                expand_video(&screen, voice, &state.sharer.borrow(), VideoSource::Screen);
                stage.append(&screen);
            }
            stage.set_visible(true);
            cards.set_vexpand(false);
            cards.set_height_request(140);
        }
        None => {
            stage.set_visible(false);
            while let Some(child) = stage.first_child() {
                stage.remove(&child);
            }
            cards.set_vexpand(true);
            cards.set_height_request(-1);
        }
    }
    for o in people {
        let tile = if o.camera {
            let tile = card();
            let identity = video_identity(o);
            tile.add_overlay(&video_view(voice, &identity, VideoSource::Camera, gtk::ContentFit::Cover));
            expand_video(&tile, voice, &identity, VideoSource::Camera);
            tile
        } else {
            let avatar = widgets::tile(&o.uid, &widgets::initial(&o.name), TileSize::Profile, false);
            avatar_card(&avatar_frame(&avatar, "large"))
        };
        tile.add_overlay(&name_tag(&Occupant { local: false, ..o.clone() }));
        cards.append(&tile);
        tiles.push((o.uid.clone(), tile));
    }
}

/// Who speaks: classes toggled, nothing rebuilt.
fn light(state: &State, snapshot: &Snapshot) {
    for (uid, tile) in state.tiles.borrow().iter() {
        let speaking = snapshot.participants.iter().any(|p| &p.identity == uid && p.speaking);
        if speaking { tile.add_css_class("speaking") } else { tile.remove_css_class("speaking") }
    }
}

/// The microphone button's menu: the input and output devices.
fn devices_menu(voice: &VoiceController) -> gtk::Popover {
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .width_request(260)
        .css_classes(["voice-menu"])
        .build();
    let inputs = gtk::DropDown::from_strings(&[t("voice_settings.loading")]);
    let outputs = gtk::DropDown::from_strings(&[t("voice_settings.loading")]);
    for (key, dropdown) in [("call.microphone", &inputs), ("call.speaker", &outputs)] {
        column.append(&gtk::Label::builder().label(t(key)).xalign(0.0).css_classes(["heading"]).build());
        dropdown.set_sensitive(false);
        column.append(dropdown);
    }
    let listening = voice.listening();
    let noise =
        gtk::CheckButton::builder().label(t("voice_settings.noise")).active(listening.noise_suppression).build();
    let v = voice.clone();
    noise.connect_toggled(move |check| {
        let (v, on) = (v.clone(), check.is_active());
        crate::runtime().spawn(async move { v.set_noise_suppression(on).await });
    });
    let gain = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 2.0, 0.05);
    gain.set_value(listening.input_volume as f64);
    gain.add_mark(1.0, gtk::PositionType::Bottom, Some("100%"));
    let v = voice.clone();
    gain.connect_value_changed(move |slider| {
        let (v, value) = (v.clone(), slider.value() as f32);
        crate::runtime().spawn(async move { v.set_input_volume(value).await });
    });
    column.append(&noise);
    column.append(&gtk::Label::builder().label(t("voice_menu.input_volume")).xalign(0.0).build());
    column.append(&gain);
    let popover = gtk::Popover::builder().child(&column).build();
    let (v, weak_in, weak_out) = (voice.clone(), inputs.downgrade(), outputs.downgrade());
    let loaded = Rc::new(Cell::new(false));
    popover.connect_show(move |_| {
        if loaded.replace(true) {
            return;
        }
        let (v, weak_in, weak_out) = (v.clone(), weak_in.clone(), weak_out.clone());
        glib::spawn_future_local(async move {
            let probe = v.clone();
            let Ok((ins, outs)) = on_tokio(async move { probe.devices().await }).await else { return };
            let (chosen_in, chosen_out) = v.selected_devices();
            for (weak, list, chosen, input) in [(&weak_in, ins, chosen_in, true), (&weak_out, outs, chosen_out, false)]
            {
                let Some(dropdown) = weak.upgrade() else { continue };
                let names: Vec<&str> = list.iter().map(|d| d.name.as_str()).collect();
                dropdown.set_model(Some(&gtk::StringList::new(&names)));
                let at = list
                    .iter()
                    .position(|d| chosen.as_deref() == Some(d.id.as_str()))
                    .or_else(|| list.iter().position(|d| d.default));
                if let Some(at) = at {
                    dropdown.set_selected(at as u32);
                }
                dropdown.set_sensitive(!list.is_empty());
                let v = v.clone();
                dropdown.connect_selected_notify(move |d| {
                    let Some(device) = list.get(d.selected() as usize) else { return };
                    let (v, id) = (v.clone(), device.id.clone());
                    glib::spawn_future_local(async move {
                        on_tokio(
                            async move { if input { v.select_input(&id).await } else { v.select_output(&id).await } },
                        )
                        .await
                    });
                });
            }
        });
    });
    popover
}
