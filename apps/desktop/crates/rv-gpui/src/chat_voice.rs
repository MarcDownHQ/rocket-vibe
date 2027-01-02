//! Voice sessions of a Vibez server in the page: who is in each room's
//! session under its row, the voice page, the panel of the call going on, the
//! rings and the cues.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::voice::{ConnectionState, ScreenQuality, Snapshot};
use rv_desktop::i18n::{t, tf};
use rv_desktop::sounds::{self, Player, Sound};
use rv_desktop::voice::{self as shared, Occupant, Rings, ShareStrip, refusal, shape, voice_keys};
use tokio::sync::broadcast::error::RecvError;

use crate::assets::icon;
use crate::call_parts::{self, Control, OnControl, Tile, controls};
use crate::chat::{ChatPage, Stage};
use crate::chat_calls::{Answer, Prompt, ring_prompt};
use crate::style::{self, fs, readable};
use crate::tile_grid::{self, tile_grid};
use crate::ui::{self, MenuItem, Pressable, Tasks};
use crate::widgets::{self, TileSize};
use crate::{call_full, voice_menu};

struct Person {
    who: Occupant,
    /// Their photo's file.
    photo: Option<String>,
}

#[derive(Default)]
pub struct State {
    following: Option<Task<()>>,
    /// The session as last drawn.
    snapshot: Snapshot,
    /// The people muted here as last drawn.
    muted_here: Vec<String>,
    /// Who is in each room's session, by room.
    people: HashMap<String, Vec<Person>>,
    /// The room the voice page shows.
    shown: Option<String>,
    joining: Option<String>,
    rings: Rings,
    /// The ring whose prompt is on screen.
    prompt: Option<(String, Prompt)>,
    /// The Rocket.Chat, Mattermost or Teams call whose prompt is on screen.
    pub(crate) incoming: Option<(String, Prompt)>,
    tone: Option<(Sound, Player)>,
    /// The direct room where the other person was in the call: their leaving ends it.
    company: Option<String>,
}

fn alone(s: &Snapshot) -> bool {
    !s.participants.iter().any(|p| !p.local)
}

fn speakers(s: &Snapshot) -> Vec<&str> {
    s.participants.iter().filter(|p| p.speaking).map(|p| p.identity.as_str()).collect()
}

impl State {
    pub fn set_tone(&mut self, wanted: Option<Sound>) {
        if self.tone.as_ref().map(|(sound, _)| *sound) != wanted {
            self.tone = wanted.and_then(|sound| Some((sound, sounds::looped(sound)?)));
        }
    }

    pub fn ringing(&self) -> bool {
        self.prompt.is_some() || self.incoming.is_some()
    }

    fn speaks(&self, uid: &str) -> bool {
        self.snapshot.participants.iter().any(|p| p.identity == uid && p.speaking)
    }
}

impl ChatPage {
    /// Another account, or none: nothing of the previous one stays.
    pub fn reset_voice(&mut self, cx: &mut Context<Self>) {
        if let Some((_, dialog)) = self.voice.prompt.take() {
            self.in_window(move |_, window, cx| dialog.close(window, cx), cx);
        }
        self.voice = State::default();
        call_full::close(cx);
    }

    /// Follows the session's voice controller, apart from the store's events:
    /// who speaks changes about ten times a second.
    pub fn follow_voice(&mut self, session: &Arc<NativeSession>, window: &mut Window, cx: &mut Context<Self>) {
        shared::apply(session);
        // Once its rooms are there.
        self.in_window(|this, window, cx| this.refresh_voice(window, cx), cx);
        let (mut changes, session) = (session.voice().changes(), session.clone());
        self.voice.following = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                if matches!(changes.recv().await, Err(RecvError::Closed)) {
                    return;
                }
                while changes.try_recv().is_ok() {}
                let followed = this.update_in(cx, |this, window, cx| {
                    let shown = this.shows_native(&session);
                    if shown {
                        this.on_voice_change(&session, window, cx);
                    }
                    shown
                });
                if !followed.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    fn on_voice_change(&mut self, session: &Arc<NativeSession>, window: &mut Window, cx: &mut Context<Self>) {
        let now = session.voice().snapshot();
        let before = std::mem::replace(&mut self.voice.snapshot, now.clone());
        let cues = shared::cues(&before, &now);
        cues.sounds.into_iter().for_each(sounds::play);
        cues.toasts.into_iter().for_each(|key| self.toast(t(key), cx));
        self.direct_call(session, &before, &now, cx);
        let mut muted: Vec<String> =
            session.voice().listening().people.into_iter().filter(|(_, p)| p.muted).map(|(uid, _)| uid).collect();
        muted.sort();
        let muted_changed = std::mem::replace(&mut self.voice.muted_here, muted) != self.voice.muted_here;
        if shape(&before) != shape(&now) || muted_changed {
            self.refresh_voice(window, cx);
        } else if speakers(&before) != speakers(&now) {
            cx.notify();
        }
    }

    /// Everything voice shows, read again: the people of each room, the
    /// panel, the voice page and the rings.
    pub fn refresh_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        self.voice.snapshot = session.voice().snapshot();
        let snapshot = self.voice.snapshot.clone();
        self.voice.people.clear();
        if session.voice_supported() {
            for room in &self.rooms {
                let people: Vec<Person> = shared::occupants(&session, &room.rid, &snapshot)
                    .into_iter()
                    .map(|who| Person {
                        photo: session.store.profile_identity(&who.uid).ok().flatten().and_then(|p| p.avatar_file_id),
                        who,
                    })
                    .collect();
                if !people.is_empty() {
                    self.voice.people.insert(room.rid.clone(), people);
                }
            }
        }
        self.voice_rings(&session, &snapshot, window, cx);
        cx.notify();
    }

    fn room_name(&self, rid: &str) -> String {
        self.rooms.iter().find(|r| r.rid == rid).map(|r| r.name.clone()).unwrap_or_default()
    }

    fn direct(&self, rid: &str) -> bool {
        self.rooms.iter().any(|r| r.rid == rid && r.kind == "d")
    }

    /// Who is in a room's session, under its row in the room list.
    pub fn voice_members(&self, rid: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let people = self.voice.people.get(rid)?;
        let (chat, session) = (self.chat.clone()?, self.native_session()?);
        let mine = self.voice.snapshot.room.as_deref() == Some(rid);
        let rows = people.iter().map(|person| {
            let who = &person.who;
            let photo = person.photo.as_ref().and_then(|id| widgets::native_photo(&chat, id, window, cx));
            let line = div()
                .id(SharedString::from(format!("occupant-{rid}-{}", who.uid)))
                .aria_label(who.name.clone())
                .flex()
                .items_center()
                .gap(px(8.))
                .child(call_parts::avatar(who, photo, TileSize::Mini, mine && self.voice.speaks(&who.uid)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(fs(12.5))
                        .font_weight(style::BOLD)
                        .text_color(rgb(style::NAME))
                        .child(readable(who.name.clone())),
                )
                .children(call_parts::state_icons(rid, who));
            with_person_menu(line, &session, who)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .ml(px(66.))
                .mr(px(12.))
                .pb(px(8.))
                .children(rows.collect::<Vec<_>>())
                .into_any_element(),
        )
    }

    /// The call going on, at the foot of the room list.
    pub fn voice_bar(&self, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.native_session()?;
        let snapshot = &self.voice.snapshot;
        let room = snapshot.room.clone()?;
        let (key, color) = match snapshot.state {
            ConnectionState::Connected => ("voice_session.connected", style::ONLINE),
            ConnectionState::Reconnecting => ("voice_session.reconnecting", style::AWAY),
            _ => ("voice_session.connecting", style::AWAY),
        };
        let sharing = snapshot.share_label();
        let mut shown = vec![Control::Microphone, Control::Menu, Control::Deafen];
        shown.extend(sharing.is_some().then_some(Control::Screen));
        if reactions(&session, &room) {
            shown.push(Control::Reaction);
        }
        shown.push(Control::Leave);
        let name = self.room_name(&room);
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .pt(px(8.))
                .pr(px(8.))
                .pb(px(8.))
                .pl(px(14.))
                .bg(rgb(style::WINDOW))
                .border_t_1()
                .border_color(rgb(style::LINE))
                .child(
                    div()
                        .id("voice-bar")
                        .pressable(Role::Button)
                        .aria_label(format!("{}, {name}", sharing.as_deref().unwrap_or(t(key))))
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .child(
                            div()
                                .truncate()
                                .text_size(fs(13.))
                                .font_weight(style::BLACK)
                                .text_color(rgb(color))
                                .child(readable(sharing.unwrap_or_else(|| t(key).to_owned()))),
                        )
                        .child(div().truncate().text_size(fs(11.5)).text_color(rgb(style::MUTED)).child(readable(name)))
                        .on_click(cx.listener(move |this, _, window, cx| this.show_voice(&room, window, cx))),
                )
                .child(controls("bar", snapshot, &shown, false, self.on_control(cx)))
                .into_any_element(),
        )
    }

    fn on_control(&self, cx: &mut Context<Self>) -> OnControl {
        let page = cx.weak_entity();
        Rc::new(move |control, at, window, cx| {
            let _ = page.update(cx, |page, cx| page.press_control(control, at, window, cx));
        })
    }

    fn press_control(&mut self, control: Control, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        match control {
            Control::Menu => {
                let page = cx.weak_entity();
                let settings = Rc::new(move |window: &mut Window, cx: &mut App| {
                    let _ = page.update(cx, |page, cx| page.open_settings(window, cx));
                });
                voice_menu::open(session.voice(), Some((session.clone(), settings)), at, window, cx);
            }
            Control::Screen if session.voice().snapshot().sharing => {
                ui::fire(async move { session.stop_screen_share().await });
            }
            Control::Screen => {
                let page = cx.weak_entity();
                let share =
                    move |source: Option<String>, quality: ScreenQuality, _: bool, _: &mut Window, cx: &mut App| {
                        let _ = page.update(cx, |page, cx| page.start_share(source, quality, cx));
                    };
                voice_menu::share_picker(session.voice(), share, window, cx);
            }
            Control::Reaction => {
                let Some(room) = session.voice().snapshot().room else { return };
                let react = |emoji: &'static str| {
                    let (session, room) = (session.clone(), room.clone());
                    MenuItem::plain(emoji, move |_, _| {
                        let (session, room) = (session.clone(), room.clone());
                        ui::fire(async move {
                            let _ = session.react_voice(&room, emoji, &rv_core::native::room_operation_id()).await;
                        });
                    })
                };
                let items = ["👏", "😂", "❤️", "🎉", "👍", "👋"].map(react).into();
                ui::menu(at, items, window, cx);
            }
            Control::Leave => ui::fire(async move { session.disconnect_voice().await }),
            _ => call_parts::toggle(session.voice(), control),
        }
    }

    fn start_share(&mut self, source: Option<String>, quality: ScreenQuality, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        cx.work(async move { session.share_screen(source, Some(quality)).await }, |this, shared, cx| {
            if let Err(error) = shared {
                this.toast(t(refusal(error.code())), cx);
            }
        });
    }

    /// Its status in words, and whether it is connected; None when this device is not in the room's session.
    fn voice_status(&self, session: &NativeSession, rid: &str) -> Option<(String, bool)> {
        let snapshot = &self.voice.snapshot;
        let mine = snapshot.room.as_deref() == Some(rid);
        let joining = self.voice.joining.as_deref() == Some(rid);
        let ringing = mine && snapshot.participants.len() < 2 && shared::rings_in(&session.rings(), rid);
        let key = match (mine, snapshot.state) {
            (true, _) if ringing => "voice_session.ringing",
            (true, ConnectionState::Connected) => "voice_session.connected",
            (true, ConnectionState::Reconnecting) => "voice_session.reconnecting",
            (true, _) => "voice_session.connecting",
            (false, _) if joining => "voice_session.connecting",
            (false, _) => return None,
        };
        let status = if mine && snapshot.encrypted {
            tf("voice_session.secure", &[("status", t(key))])
        } else {
            t(key).to_owned()
        };
        Some((status, mine && snapshot.state == ConnectionState::Connected))
    }

    pub fn voice_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (Some(rid), Some(session)) = (self.voice.shown.clone(), self.native_session()) else {
            return div().into_any_element();
        };
        let snapshot = &self.voice.snapshot;
        let mine = snapshot.room.as_deref() == Some(rid.as_str());
        let none = Vec::new();
        let people = self.voice.people.get(&rid).unwrap_or(&none);
        let status = self.voice_status(&session, &rid);
        let sharer = people.iter().map(|p| &p.who).find(|o| mine && o.screen).cloned();
        let joinable = !mine && self.voice.joining.as_deref() != Some(rid.as_str()) && session.voice_supported();
        let reacted = session.voice_reactions(&rid).iter().map(|r| r.emoji.as_str()).collect::<Vec<_>>().join("  ");
        let mut shown = vec![Control::Microphone, Control::Menu, Control::Deafen, Control::Camera, Control::Screen];
        if reactions(&session, &rid) {
            shown.push(Control::Reaction);
        }
        shown.push(Control::Leave);
        let header = div()
            .flex_none()
            .h(px(47.))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(6.))
            .when(self.narrow, |bar| {
                bar.child(ui::icon_button("back", IconName::ChevronLeft, t("nav.back")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.content_shown = false;
                        cx.notify();
                    },
                )))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .child(icon(IconName::Volume2).size(px(16.)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(style::DISPLAY)
                            .font_weight(style::BOLD)
                            .text_size(fs(17.))
                            .child(readable(self.room_name(&rid))),
                    ),
            )
            .child({
                use gpui_kit::component::button::{Button, ButtonVariants};
                let rid = rid.clone();
                Button::new("open-chat").ghost().label(t("voice_session.open_chat")).on_click(cx.listener(
                    move |this, _, window, cx| {
                        if this.current_rid().as_deref() != Some(rid.as_str()) {
                            this.user_navigation(cx);
                            this.open_room(&rid, window, cx);
                        }
                        this.stage = Stage::Room;
                        this.composer.update(cx, |composer, cx| composer.focus(window, cx));
                        cx.notify();
                    },
                ))
            });
        let stage = match &sharer {
            Some(sharer) => self.voice_stage(&session, sharer, people, window, cx).into_any_element(),
            None if people.is_empty() => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(fs(14.))
                .text_color(rgb(style::MUTED))
                .child(readable(t("voice_session.empty")))
                .into_any_element(),
            None => div()
                .flex_1()
                .min_h_0()
                .child(tile_grid(people.iter().map(|person| self.person_tile(&session, person, mine)).collect()))
                .into_any_element(),
        };
        div()
            .id("voice-page")
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .pt(px(20.))
                    .pb(px(24.))
                    .px(px(16.))
                    .children(status.map(|(status, connected)| {
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.))
                            .text_size(fs(14.))
                            .font_weight(style::BOLD)
                            .text_color(rgb(if connected { style::ONLINE } else { style::AWAY }))
                            .when(mine && snapshot.encrypted, |line| line.child(icon(IconName::Lock).size(px(14.))))
                            .child(readable(status))
                    }))
                    .children(ShareStrip::of(snapshot).filter(|strip| mine && strip.live).map(|strip| {
                        let session = session.clone();
                        call_parts::share_strip(&strip, move |_, _, _| {
                            let session = session.clone();
                            ui::fire(async move { session.stop_screen_share().await });
                        })
                    }))
                    .child(stage)
                    .when(joinable, |page| {
                        page.child(div().flex_none().flex().justify_center().child(
                            widgets::cta("join-voice", t("voice_session.join"), true).w(px(260.)).on_click(
                                cx.listener(move |this, _, window, cx| this.join_voice(&rid, false, window, cx)),
                            ),
                        ))
                    })
                    .child(
                        div()
                            .flex_none()
                            .min_h(px(44.))
                            .line_height(px(44.))
                            .text_center()
                            .text_size(fs(32.))
                            .child(readable(reacted)),
                    )
                    .when(mine, |page| {
                        page.child(controls("page", snapshot, &shown, true, self.on_control(cx)).justify_center())
                    }),
            )
            .into_any_element()
    }

    fn person_tile(&self, session: &Arc<NativeSession>, person: &Person, mine: bool) -> tile_grid::Tile {
        let (session, who, photo) = (session.clone(), person.who.clone(), person.photo.clone());
        let (chat, speaking) = (self.chat.clone(), mine && self.voice.speaks(&person.who.uid));
        Box::new(move |window, cx| {
            let photo =
                photo.zip(chat.as_ref()).and_then(|(photo, chat)| widgets::native_photo(chat, &photo, window, cx));
            let tile = Tile {
                voice: session.voice(),
                camera: (mine && who.camera).then(|| who.uid.clone()),
                who: &who,
                photo,
                speaking,
                you: true,
            };
            with_person_menu(call_parts::person_tile(tile, window, cx), &session, &who).into_any_element()
        })
    }

    /// The room's one shared screen takes most of the page; the people go in
    /// a narrow column at its right, cameras as thumbnails.
    fn voice_stage(
        &self,
        session: &Arc<NativeSession>,
        sharer: &Occupant,
        people: &[Person],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let label = tf("voice_session.screen_of", &[("name", &sharer.name)]);
        let waiting = sharer.screen_waiting();
        let stage =
            call_parts::stage(session.voice(), &sharer.uid, Some(label), waiting, true, window, cx).into_any_element();
        let mut column = Vec::new();
        for person in people {
            let who = &person.who;
            let face = if who.camera {
                let camera = rv_core::voice::VideoSource::Camera;
                let open = {
                    let (voice, uid) = (session.voice().clone(), who.uid.clone());
                    move |window: &mut Window, cx: &mut App| call_full::open(&voice, &uid, camera, false, window, cx)
                };
                let view = call_parts::video(session.voice(), &who.uid, camera, true, window, cx);
                div()
                    .id(SharedString::from(format!("mini-{}", who.uid)))
                    .w(px(160.))
                    .h(px(90.))
                    .overflow_hidden()
                    .rounded(px(10.))
                    .relative()
                    .child(view)
                    .child(call_parts::expand(format!("mini-full-{}", who.uid).into(), open.clone()))
                    .on_click(move |event, window, cx| {
                        if event.click_count() == 2 {
                            open(window, cx);
                        }
                    })
                    .into_any_element()
            } else {
                let photo = person
                    .photo
                    .as_ref()
                    .zip(self.chat.as_ref())
                    .and_then(|(photo, chat)| widgets::native_photo(chat, photo, window, cx));
                call_parts::avatar(who, photo, TileSize::Room, self.voice.speaks(&who.uid)).into_any_element()
            };
            let card = call_parts::card(self.voice.speaks(&who.uid))
                .id(SharedString::from(format!("strip-{}", who.uid)))
                .flex_none()
                .p(px(8.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(face)
                .child(
                    div()
                        .max_w(px(140.))
                        .truncate()
                        .text_size(fs(12.))
                        .font_weight(style::BOLD)
                        .child(readable(who.name.clone())),
                );
            column.push(with_person_menu(card, session, who));
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap(px(14.))
            .child(stage)
            .child(div().id("strip").flex_none().overflow_y_scroll().flex().flex_col().gap(px(10.)).children(column))
    }

    /// The voice page of a room, whose chat is opened behind it.
    pub fn show_voice(&mut self, rid: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_rid().as_deref() != Some(rid) {
            self.user_navigation(cx);
            self.open_room(rid, window, cx);
        }
        self.voice.shown = Some(rid.to_owned());
        self.stage = Stage::Voice;
        self.content_shown = true;
        cx.notify();
    }

    /// The header's call button: what it says, when the server has voice.
    pub fn voice_call_label(&self) -> Option<SharedString> {
        let (session, open) = (self.native_session()?, self.current.as_ref()?);
        let key = if open.kind == "d" { "voice_session.start_call" } else { "voice_session.join" };
        session.voice_supported().then(|| t(key).into())
    }

    /// The header's call button: the open room's voice session, ringing the
    /// other member of a direct room nobody else is in yet.
    pub fn voice_call(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(open)) = (self.native_session(), self.current.clone()) else { return };
        // Nobody but this account in the session (a call left alone counts): ring.
        let me = &session.info.user_id;
        let ring = open.kind == "d" && session.voice_participants(&open.rid).iter().all(|p| &p.user.id == me);
        self.join_voice(&open.rid, ring, window, cx);
    }

    /// Joins the room's session (`ring` calls the other member of a direct
    /// room) and shows its page; already in it, only the page.
    pub fn join_voice(&mut self, rid: &str, ring: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        // Only a direct room rings.
        let ring = ring && !self.rooms.iter().any(|room| room.rid == rid && room.kind != "d");
        self.show_voice(rid, window, cx);
        let snapshot = session.voice().snapshot();
        // Already in it: the page only, unless calling again a direct room
        // nobody else is in (the join asks the server to ring once more).
        let here = snapshot.room.as_deref() == Some(rid);
        if here && !(ring && alone(&snapshot)) || self.voice.joining.is_some() {
            return;
        }
        self.voice.joining = Some(rid.to_owned());
        self.refresh_voice(window, cx);
        let (keys, joining, room) = (voice_keys(&session, rid), session.clone(), rid.to_owned());
        cx.work_in(
            window,
            async move { joining.connect_voice(&room, ring, Some(keys)).await },
            move |this, joined, window, cx| this.voice_joined(&session, joined, window, cx),
        );
    }

    fn voice_joined(
        &mut self,
        session: &Arc<NativeSession>,
        joined: Result<(), rv_core::native::Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.shows_native(session) {
            return;
        }
        self.voice.joining = None;
        if let Err(error) = joined {
            self.toast(t(refusal(error.code())), cx);
        }
        self.refresh_voice(window, cx);
    }

    /// A click on a voice channel of the list joins its session.
    pub fn voice_channel_opened(&mut self, rid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        if session.voice_supported() && self.rooms.iter().any(|r| r.rid == rid && r.voice) {
            self.join_voice(rid, false, window, cx);
        }
    }

    /// An incoming call rings with a prompt and the ringtone, an outgoing one
    /// with the ringback; a missed or declined one ends on its cue.
    fn voice_rings(
        &mut self,
        session: &Arc<NativeSession>,
        snapshot: &Snapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.voice.rings.look(&session.rings(), &session.info.user_id, snapshot);
        if now.missed {
            sounds::play(Sound::Missed);
        }
        if now.unanswered && alone(snapshot) {
            let session = session.clone();
            ui::fire(async move { session.disconnect_voice().await });
        }
        let shown = self.voice.prompt.as_ref().map(|(id, _)| id.clone());
        if shown.is_some()
            && shown.as_ref() != now.incoming.as_ref().map(|ring| &ring.id)
            && let Some((_, dialog)) = self.voice.prompt.take()
        {
            dialog.close(window, cx);
        }
        if let Some(ring) = now.incoming.clone().filter(|ring| shown.as_ref() != Some(&ring.id)) {
            let page = cx.weak_entity();
            let (id, room) = (ring.id.clone(), ring.room.clone());
            let answer = move |answer: Answer, window: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |page, cx| page.answer_voice(&id, &room, answer, window, cx));
            };
            let body = tf("voice_session.incoming_from", &[("name", &ring.caller)]);
            self.voice.prompt = Some((ring.id, ring_prompt(body, Some("voice_session.accept"), answer, window, cx)));
        }
        let direct = snapshot.room.as_deref().is_some_and(|rid| self.direct(rid));
        // Do not disturb: the prompt shows, silently, as the server rings no device.
        let quiet = session.quiet_now() || rv_desktop::server_rail::is_muted(&session.info);
        self.voice.set_tone(now.tone(snapshot, direct, quiet));
    }

    fn answer_voice(&mut self, ring: &str, room: &str, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, dialog)) = self.voice.prompt.take_if(|(id, _)| id == ring) else { return };
        dialog.close(window, cx);
        self.voice.set_tone(None);
        match answer {
            Answer::Accept => self.accept_voice_ring(ring, room, window, cx),
            Answer::Decline => {
                self.voice.rings.answer(ring);
                let Some(session) = self.native_session() else { return };
                let ring = ring.to_owned();
                ui::fire(async move { session.decline_ring(&ring).await });
            }
        }
    }

    /// Answers the ring and joins its room's voice session.
    pub fn accept_voice_ring(&mut self, ring: &str, room: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        self.voice.rings.answer(ring);
        self.show_voice(room, window, cx);
        self.voice.joining = Some(room.to_owned());
        let keys = voice_keys(&session, room);
        let (answering, ring, room) = (session.clone(), ring.to_owned(), room.to_owned());
        cx.work_in(
            window,
            async move { answering.answer_ring(&ring, &room, Some(keys)).await },
            move |this, joined, window, cx| this.voice_joined(&session, joined, window, cx),
        );
    }

    /// A direct call: over, it gives the chat back; the other person gone (a
    /// short grace for a reconnection or a device switch), it hangs up here too.
    fn direct_call(&mut self, session: &Arc<NativeSession>, before: &Snapshot, now: &Snapshot, cx: &mut Context<Self>) {
        if let Some(rid) = before.room.as_deref()
            && now.room.is_none()
            && self.direct(rid)
            && self.voice.shown.as_deref() == Some(rid)
            && self.stage == Stage::Voice
        {
            self.stage = Stage::Room;
            cx.notify();
        }
        let Some(rid) = now.room.clone().filter(|rid| self.direct(rid)) else {
            self.voice.company = None;
            return;
        };
        if now.state != ConnectionState::Connected {
            return;
        }
        if !alone(now) {
            self.voice.company = Some(rid);
            return;
        }
        if self.voice.company.take().as_ref() != Some(&rid) {
            return;
        }
        let session = session.clone();
        ui::fire(async move {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let now = session.voice().snapshot();
            if now.room.as_ref() == Some(&rid) && alone(&now) {
                session.disconnect_voice().await;
            }
        });
    }
}

/// Reactions go to the whole room in the clear: none in an encrypted one.
fn reactions(session: &NativeSession, rid: &str) -> bool {
    session.social_supported("voice_reactions") && session.store.room_encrypted(rid).is_ok_and(|encrypted| !encrypted)
}

/// A right click on someone else opens how they play here.
fn with_person_menu(on: Stateful<Div>, session: &Arc<NativeSession>, who: &Occupant) -> Stateful<Div> {
    if who.local {
        return on;
    }
    let (session, uid, name) = (session.clone(), who.uid.clone(), who.name.clone());
    on.on_mouse_down(MouseButton::Right, move |event, window, cx| {
        cx.stop_propagation();
        voice_menu::person(&session, &uid, &name, event.position, window, cx);
    })
}
