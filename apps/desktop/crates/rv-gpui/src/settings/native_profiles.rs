//! My account on a Vibez server: status, privacy, do not disturb, language,
//! the changes still waiting for the server, and the profile editor. A change
//! is kept until the server confirms it, so it can be resumed or dropped.

use std::io::Cursor;
use std::path::Path;

use gpui_kit::component::Disableable;
use gpui_kit::component::input::InputState;
use image::ImageDecoder;
use rv_core::account::STATUSES;
use rv_core::native::store::{AvatarUpload, ProfileOperation, SavedProfileOperation};
use rv_core::native::{Error, profiles::*, quiet};

use super::*;
use crate::form::{ButtonRow, PageId, Row, SwitchRow, TextRow, flat_button};
use crate::ui::{Tasks, toast};
use crate::widgets::{self, TileSize};

const SLOTS: [&str; 3] = ["profile", "preferences", "avatar"];
const PHOTO_SIDE: u32 = 512;
const PHOTO_BYTES: usize = 2 * 1024 * 1024;

/// A chosen picture as a native photo: upright, at most 512 pixels, PNG, at
/// most 2 MiB; None when it is no image or still too heavy.
pub(super) fn photo_png(path: &Path) -> Option<Vec<u8>> {
    let mut decoder = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    if picture.width() > PHOTO_SIDE || picture.height() > PHOTO_SIDE {
        picture = picture.resize(PHOTO_SIDE, PHOTO_SIDE, image::imageops::FilterType::Lanczos3);
    }
    let mut bytes = Vec::new();
    picture.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).ok()?;
    Some(bytes).filter(|bytes| bytes.len() <= PHOTO_BYTES)
}

/// The values of `STATUSES` and `NOTIFICATION_CHOICES`, in their order.
const PRESENCES: [PresenceStatus; 4] =
    [PresenceStatus::Online, PresenceStatus::Away, PresenceStatus::Busy, PresenceStatus::Offline];
const NOTIFY: [DesktopNotifications; 4] = [
    DesktopNotifications::Default,
    DesktopNotifications::All,
    DesktopNotifications::Mention,
    DesktopNotifications::Nothing,
];

fn at<T: PartialEq>(values: &[T], value: &T) -> usize {
    values.iter().position(|v| v == value).unwrap_or(0)
}

/// A profile change that keeps the fields `edit` leaves alone.
fn profile_change(own: &OwnProfile, edit: impl FnOnce(&mut UpdateProfile)) -> ProfileOperation {
    let profile = &own.profile;
    let mut input = UpdateProfile {
        operation_id: rv_core::native::room_operation_id(),
        expected_revision: profile.revision.clone(),
        username: profile.user.username.clone(),
        display_name: profile.user.display_name.clone(),
        bio: profile.bio.clone(),
        status: profile.status,
        status_text: profile.status_text.clone(),
    };
    edit(&mut input);
    ProfileOperation::Profile { input }
}

/// A preferences change: the fields `edit` leaves absent are kept by the server.
fn preferences_change(own: &OwnProfile, edit: impl FnOnce(&mut UpdatePreferences)) -> ProfileOperation {
    let preferences = &own.preferences;
    let mut input = UpdatePreferences {
        operation_id: rv_core::native::room_operation_id(),
        expected_revision: preferences.revision.clone(),
        language: preferences.language.clone(),
        clock_24h: preferences.clock_24h,
        push_enabled: preferences.push_enabled,
        push_mentions_only: preferences.push_mentions_only,
        desktop_notifications: preferences.desktop_notifications,
        quiet_hours: None,
        muted_until: None,
        share_read_receipts: None,
    };
    edit(&mut input);
    ProfileOperation::Preferences { input }
}

/// The preferences as they will be once the change still waiting goes through.
fn expected_preferences(own: &OwnProfile, waiting: Option<&ProfileOperation>) -> UserPreferences {
    let mut preferences = own.preferences.clone();
    if let Some(ProfileOperation::Preferences { input }) = waiting {
        preferences.language.clone_from(&input.language);
        preferences.desktop_notifications = input.desktop_notifications;
        if let Some(window) = &input.quiet_hours {
            preferences.quiet_hours.clone_from(window);
        }
        if let Some(until) = &input.muted_until {
            preferences.muted_until.clone_from(until);
        }
        if let Some(share) = input.share_read_receipts {
            preferences.share_read_receipts = share;
        }
    }
    preferences
}

enum Action {
    Change(ProfileOperation),
    Resume(&'static str),
    Discard(&'static str, String),
}

fn failure(error: &Error) -> &'static str {
    match error.code() {
        "reauthentication_required" => "security.required",
        "revision_conflict" => "profile.conflict",
        "profile_action_pending" => "profile.pending",
        _ => "settings.save_failed",
    }
}

pub(super) struct Profile {
    host: Host,
    session: Arc<NativeSession>,
    /// None until the server said who I am.
    own: Option<OwnProfile>,
    /// The changes waiting for the server, by slot.
    waiting: [Option<SavedProfileOperation>; 3],
    busy: bool,
    status_text: Entity<InputState>,
    from: Entity<InputState>,
    to: Entity<InputState>,
    /// The hours last typed were not a time.
    refused: bool,
    /// What the fields were last filled from.
    filled: String,
    /// The remote revision last asked for, and on which connection.
    asked: String,
}

impl Profile {
    pub(super) fn new(host: &Host, session: Arc<NativeSession>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |value: String| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        };
        let this = Profile {
            host: host.clone(),
            own: None,
            refused: false,
            waiting: Default::default(),
            busy: false,
            status_text: field(String::new()),
            from: field(quiet::clock(quiet::DEFAULT_START)),
            to: field(quiet::clock(quiet::DEFAULT_END)),
            filled: String::new(),
            asked: String::new(),
            session,
        };
        if this.session.profiles_available() {
            let session = this.session.clone();
            cx.work_in(window, async move { session.own_profile().await }, |this, found, window, cx| match found {
                Ok(own) => {
                    this.own = Some(own);
                    this.look(window, cx);
                    this.watch(window, cx);
                }
                Err(_) => toast(t("settings.save_failed"), window, cx),
            });
        }
        this
    }

    /// Looks again every quarter of a second: the worker that sends the waiting
    /// changes, the other devices and a mute's end tell no view.
    fn watch(&self, window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let going = this.update_in(cx, |this, window, cx| {
                    this.look(window, cx);
                    !this.session.is_closed()
                });
                if !going.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = &self.own else { return };
        let waiting = SLOTS.map(|slot| self.session.store.profile_operation(slot).ok().flatten());
        let muted = quiet::muted_until(&own.preferences, chrono::Utc::now()).is_some();
        let state = format!(
            "{}:{}:{}:{muted}:{:?}",
            own.profile.revision,
            own.preferences.revision,
            self.busy,
            waiting.iter().map(|op| op.as_ref().map(|op| (op.command.id(), op.phase.as_str()))).collect::<Vec<_>>()
        );
        if state != self.filled {
            self.filled = state;
            self.waiting = waiting;
            self.fill(window, cx);
        }
        self.follow(window, cx);
    }

    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = &self.own else { return };
        let text = match self.waiting[0].as_ref().map(|saved| &saved.command) {
            Some(ProfileOperation::Profile { input }) => input.status_text.clone(),
            _ => own.profile.status_text.clone(),
        };
        let preferences = self.preferences().unwrap_or_else(|| own.preferences.clone());
        if i18n::saved_choice() != preferences.language {
            i18n::save_choice(&preferences.language);
        }
        let hours = preferences.quiet_hours.as_ref();
        let from = quiet::clock(hours.map_or(quiet::DEFAULT_START, |w| w.start_minute));
        let to = quiet::clock(hours.map_or(quiet::DEFAULT_END, |w| w.end_minute));
        for (input, value) in [(&self.status_text, text), (&self.from, from), (&self.to, to)] {
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        cx.notify();
    }

    /// Another device changed the profile: asks for it, once per revision.
    fn follow(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(own) = self.own.as_ref().filter(|_| !self.busy) else { return };
        let head = self.session.store.profile_identity(&self.session.info.user_id).ok().flatten();
        let Some(head) = head.filter(|head| head.revision != own.profile.revision) else { return };
        let asked = format!("{}:{:?}", head.revision, self.session.status().connection);
        if asked == self.asked {
            return;
        }
        self.asked = asked;
        self.busy = true;
        let session = self.session.clone();
        cx.work_in(window, async move { session.own_profile().await }, |this, own, window, cx| {
            this.busy = false;
            if let Ok(own) = own {
                this.own = Some(own);
            }
            this.look(window, cx);
        });
    }

    fn preferences(&self) -> Option<UserPreferences> {
        Some(expected_preferences(self.own.as_ref()?, self.waiting[1].as_ref().map(|saved| &saved.command)))
    }

    fn submit(
        &mut self,
        action: Action,
        done: impl FnOnce(bool, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.session.is_closed() || std::mem::replace(&mut self.busy, true) {
            return;
        }
        cx.notify();
        let (session, this, host) = (self.session.clone(), cx.weak_entity(), self.host.clone());
        let answer = async move {
            match action {
                Action::Change(command) => session.change_profile(command).await,
                Action::Resume(slot) => session.resume_profile_operation(slot).await,
                Action::Discard(slot, id) => {
                    if !session.dismiss_profile_operation(slot, &id).await? {
                        return Err(Error::Protocol("profile_action_pending"));
                    }
                    session.own_profile().await
                }
            }
        };
        self.host.work(
            answer,
            move |result: Result<OwnProfile, Error>, window, cx| {
                let error =
                    result.as_ref().err().map(|error| (failure(error), error.code() == "reauthentication_required"));
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    if let Ok(own) = result {
                        this.own = Some(own);
                    }
                    this.look(window, cx);
                });
                toast(t(error.map_or("settings.saved", |(key, _)| key)), window, cx);
                if error.is_some_and(|(_, reauthenticate)| reauthenticate) {
                    host.select(SECURITY.0, window, cx);
                }
                done(error.is_none(), window, cx);
            },
            window,
            cx,
        );
    }

    fn change(
        &mut self,
        make: impl FnOnce(&OwnProfile) -> ProfileOperation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(own) = self.own.as_ref().filter(|_| !self.busy) {
            let command = make(own);
            self.submit(Action::Change(command), |_, _, _| {}, window, cx);
        }
        cx.notify();
    }

    fn save_status(&mut self, status: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.status_text.read(cx).value().to_string();
        let status = status.map(|at| PRESENCES[at]);
        self.change(
            |own| {
                profile_change(own, |input| {
                    input.status = status.unwrap_or(input.status);
                    input.status_text = text;
                })
            },
            window,
            cx,
        );
    }

    /// The window of quiet hours the two fields say, or none; a time that is
    /// not one is told, and nothing is sent.
    fn save_hours(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let hours = if on {
            let hours = quiet::window(&self.from.read(cx).value(), &self.to.read(cx).value());
            self.refused = hours.is_none();
            if self.refused {
                cx.notify();
                return toast(t("dnd.invalid_time"), window, cx);
            }
            hours
        } else {
            self.refused = false;
            None
        };
        self.change(|own| preferences_change(own, |input| input.quiet_hours = Some(hours)), window, cx);
    }

    pub(super) fn language(&mut self, cx: &mut Context<Self>) -> Group {
        let current = self.preferences().map_or_else(i18n::saved_choice, |preferences| preferences.language);
        let pick = cx.listener(|this, at: &usize, window, cx| {
            let choice = LANGUAGE_CHOICES[*at];
            this.change(|own| preferences_change(own, |input| input.language = choice.into()), window, cx);
        });
        Group::titled(t("settings.language")).child(
            ChoiceRow::new(
                "language",
                t("settings.language"),
                app::language_labels(),
                position(&LANGUAGE_CHOICES, &current),
                pick,
            )
            .subtitle(t("settings.language_restart"))
            .disabled(!self.ready(1)),
        )
    }

    /// Whether a slot takes a change now.
    fn ready(&self, slot: usize) -> bool {
        self.own.is_some() && !self.busy && self.waiting[slot].is_none()
    }

    /// When my notifications show, and do not disturb: the server holds push
    /// and call rings back, and this app's own notifications follow.
    pub(super) fn notifications(&mut self, cx: &mut Context<Self>) -> Vec<Group> {
        if !self.session.profiles_available() {
            return Vec::new();
        }
        let ready = self.ready(1);
        let preferences = self.preferences();
        let preferences = preferences.as_ref();
        let notify = preferences.map_or(0, |p| at(&NOTIFY, &p.desktop_notifications));
        let pick = cx.listener(|this, picked: &usize, window, cx| {
            let choice = NOTIFY[*picked];
            this.change(|own| preferences_change(own, |input| input.desktop_notifications = choice), window, cx);
        });
        let mute = cx.listener(|this, at: &usize, window, cx| {
            let choice = match at {
                1 => "hour",
                2 => "morning",
                3 => "off",
                _ => return,
            };
            let until = quiet::mute_end(choice, chrono::Local::now());
            this.change(|own| preferences_change(own, |input| input.muted_until = Some(until)), window, cx);
        });
        let until = preferences.and_then(|p| quiet::muted_until(p, chrono::Utc::now()));
        let mut choices =
            vec![t(if until.is_some() { "dnd.muted" } else { "dnd.off" }), t("dnd.hour"), t("dnd.morning")];
        if until.is_some() {
            choices.push(t("dnd.unmute"));
        }
        let until = until
            .map(|until| until.with_timezone(&chrono::Local).format("%H:%M").to_string())
            .map(|time| i18n::tf("dnd.until", &[("time", &time)]))
            .unwrap_or_default();
        let hours = preferences.and_then(|p| p.quiet_hours.as_ref());
        let switch = cx.listener(|this, on: &bool, window, cx| this.save_hours(*on, window, cx));
        let every_day = hours.map(|hours| i18n::tf("dnd.every_day", &[("zone", &hours.time_zone)])).unwrap_or_default();
        let refused = self.refused;
        let times = hours.map(|hours| {
            [
                ("from", "dnd.from", &self.from, quiet::clock(hours.start_minute)),
                ("to", "dnd.to", &self.to, quiet::clock(hours.end_minute)),
            ]
            .map(|(id, key, input, saved)| {
                TextRow::new(id, t(key), input)
                    .disabled(!ready)
                    .refused(refused)
                    .on_apply(saved, act(cx, |this, window, cx| this.save_hours(true, window, cx)))
            })
        });
        vec![
            Group::titled(t("settings.notifications")).child(
                ChoiceRow::new(
                    "notify",
                    t("settings.desktop_notifications"),
                    NOTIFICATION_CHOICES.map(|choice| t(&format!("settings.notify_{choice}"))),
                    notify,
                    pick,
                )
                .disabled(!ready),
            ),
            Group::titled(t("dnd.title"))
                .description(t("dnd.description"))
                .child(ChoiceRow::new("mute", t("dnd.mute"), choices, 0, mute).subtitle(until).disabled(!ready))
                .child(
                    SwitchRow::new("quiet-hours", t("dnd.quiet_hours"), hours.is_some(), switch)
                        .subtitle(every_day)
                        .disabled(!ready),
                )
                .children(times.into_iter().flatten()),
        ]
    }

    /// The changes waiting for the server, each to resume or drop.
    fn waiting_group(&self, cx: &Context<Self>) -> Option<Group> {
        let rows: Vec<Row> = SLOTS
            .iter()
            .zip(&self.waiting)
            .filter_map(|(slot, saved)| {
                let saved = saved.as_ref()?;
                let (failed, proof) = (saved.phase == "failed", saved.phase == "proof");
                let state = if proof {
                    "security.required"
                } else if failed {
                    "settings.save_failed"
                } else {
                    "profile.pending"
                };
                let button = |discard: bool| {
                    let id = saved.command.id().to_owned();
                    let run = cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let action = if discard { Action::Discard(slot, id.clone()) } else { Action::Resume(slot) };
                        this.submit(action, |_, _, _| {}, window, cx);
                    });
                    let (id, key) = if discard { ("discard", "profile.discard") } else { ("resume", "profile.resume") };
                    flat_button(id, t(key)).disabled(self.busy).on_click(run)
                };
                let row =
                    Row::new(*slot, t(&format!("profile.pending_{slot}"))).subtitle(t(state)).suffix(button(failed));
                Some(if proof { row.suffix(button(true)) } else { row })
            })
            .collect();
        (!rows.is_empty()).then(|| Group::new().children(rows))
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = self.own.clone().filter(|_| !self.busy) else { return };
        let (host, profile) = (self.host.clone(), cx.entity());
        let saved = self.waiting[0].clone();
        let editor = cx.new(|cx| Editor::new(host, profile, own, saved, window, cx));
        let page = self.host.push(t("settings.edit_profile"), editor.clone(), cx);
        editor.update(cx, |editor, _| editor.page = Some(page));
    }

    fn photo(&self, window: &Window, cx: &mut App) -> Div {
        let username = self.own.as_ref().map_or(&self.session.info.username, |own| &own.profile.user.username);
        let chat = Chat::Native(self.session.clone());
        let photo = self
            .own
            .as_ref()
            .and_then(|own| own.profile.avatar_file_id.as_deref())
            .and_then(|id| widgets::native_photo(&chat, id, window, cx));
        widgets::tile(username, widgets::initial(username), TileSize::Room, false, photo)
    }
}

impl Render for Profile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let info = &self.session.info;
        let name = self.own.as_ref().map_or(&info.username, |own| &own.profile.user.display_name);
        let mut me = Row::new("me", name.clone())
            .subtitle(format!("@{} · {}", info.username, host_of(&info.base_url)))
            .prefix(self.photo(window, cx));
        if !self.session.profiles_available() {
            return form::page().child(Group::new().child(me));
        }
        me = me.suffix(
            flat_button("edit", t("settings.edit_profile"))
                .disabled(self.own.is_none() || self.busy)
                .on_click(cx.listener(|this, _, window, cx| this.edit(window, cx))),
        );
        let (status, saved) = match (&self.waiting[0], &self.own) {
            (Some(SavedProfileOperation { command: ProfileOperation::Profile { input }, .. }), _) => {
                (at(&PRESENCES, &input.status), input.status_text.clone())
            }
            (_, Some(own)) => (at(&PRESENCES, &own.profile.status), own.profile.status_text.clone()),
            _ => Default::default(),
        };
        let pick = cx.listener(|this, at: &usize, window, cx| this.save_status(Some(*at), window, cx));
        let share = cx.listener(|this, on: &bool, window, cx| {
            let on = *on;
            this.change(|own| preferences_change(own, |input| input.share_read_receipts = Some(on)), window, cx);
        });
        form::page()
            .child(Group::new().child(me))
            .child(
                Group::titled(t("settings.status"))
                    .child(
                        ChoiceRow::new(
                            "presence",
                            t("settings.presence"),
                            STATUSES.map(|status| t(&format!("presence.{status}"))),
                            status,
                            pick,
                        )
                        .disabled(!self.ready(0)),
                    )
                    .child(
                        TextRow::new("status-text", t("settings.status_text"), &self.status_text)
                            .disabled(!self.ready(0))
                            .on_apply(saved, act(cx, |this, window, cx| this.save_status(None, window, cx))),
                    ),
            )
            .child(
                Group::titled(t("settings.privacy")).child(
                    SwitchRow::new(
                        "read-receipts",
                        t("settings.read_receipts"),
                        self.preferences().is_some_and(|p| p.share_read_receipts),
                        share,
                    )
                    .subtitle(t("settings.read_receipts_hint"))
                    .disabled(!self.ready(1)),
                ),
            )
            .children(self.waiting_group(cx))
    }
}

/// Name, username, bio and photo. The address is changed on the security page.
struct Editor {
    host: Host,
    profile: Entity<Profile>,
    page: Option<PageId>,
    /// The profile the fields were filled from: its revision goes with the change.
    base: OwnProfile,
    name: Entity<InputState>,
    username: Entity<InputState>,
    email: Entity<InputState>,
    bio: Entity<InputState>,
}

impl Editor {
    fn new(
        host: Host,
        profile: Entity<Profile>,
        base: OwnProfile,
        saved: Option<SavedProfileOperation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (name, username, bio) = match saved.map(|saved| saved.command) {
            Some(ProfileOperation::Profile { input }) => (input.display_name, input.username, input.bio),
            _ => {
                let shown = &base.profile;
                (shown.user.display_name.clone(), shown.user.username.clone(), shown.bio.clone())
            }
        };
        let mut field = |value: String| cx.new(|cx| InputState::new(window, cx).default_value(value));
        let editor = Editor {
            host,
            page: None,
            name: field(name),
            username: field(username),
            email: field(base.email.clone().unwrap_or_default()),
            bio: field(bio),
            base,
            profile: profile.clone(),
        };
        cx.observe(&profile, |this, profile, cx| {
            // The rest of the profile moved on (its photo): the fields still stand on it.
            if let Some(own) = &profile.read(cx).own
                && same_fields(&this.base, own)
            {
                this.base = own.clone();
            }
            cx.notify();
        })
        .detach();
        editor
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.profile.read(cx).session.clone();
        let saved = session.store.profile_operation("profile").ok().flatten();
        let clearing = saved.as_ref().is_some_and(|saved| saved.phase == "failed");
        let action = match saved {
            Some(saved) if clearing => Action::Discard("profile", saved.command.id().to_owned()),
            Some(_) => Action::Resume("profile"),
            None => {
                let text = |input: &Entity<InputState>| input.read(cx).value().to_string();
                let (name, username, bio) = (text(&self.name), text(&self.username), text(&self.bio));
                Action::Change(profile_change(&self.base, |input| {
                    input.display_name = name.trim().to_owned();
                    input.username = username.trim().to_owned();
                    input.bio = bio;
                }))
            }
        };
        let (this, host, page) = (cx.weak_entity(), self.host.clone(), self.page);
        let done = move |success: bool, window: &mut Window, cx: &mut App| {
            if !success {
                return;
            }
            if clearing {
                let _ = this.update(cx, |this, cx| this.restart(window, cx));
            } else if let Some(page) = page {
                host.pop_if(page, cx);
            }
        };
        self.profile.update(cx, |profile, cx| profile.submit(action, done, window, cx));
    }

    /// The failed change is dropped: the fields go back to the profile.
    fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(own) = self.profile.read(cx).own.clone() {
            self.base = own;
        }
        let shown = &self.base.profile;
        for (input, value) in
            [(&self.name, &shown.user.display_name), (&self.username, &shown.user.username), (&self.bio, &shown.bio)]
        {
            input.update(cx, |input, cx| input.set_value(value.clone(), window, cx));
        }
        cx.notify();
    }

    fn change_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (profile, host) = (self.profile.clone(), self.host.clone());
        self.host.pick_file(
            t("settings.photo_change"),
            move |path, window, cx| {
                let picture = async move { tokio::task::spawn_blocking(move || photo_png(&path)).await.ok().flatten() };
                host.work(
                    picture,
                    move |png, window, cx| match png {
                        Some(png) => profile.update(cx, |profile, cx| profile.save_photo(Some(png), window, cx)),
                        None => toast(t("settings.save_failed"), window, cx),
                    },
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }
}

/// Whether two states of a profile hold the same fields for the editor.
fn same_fields(a: &OwnProfile, b: &OwnProfile) -> bool {
    let key = |own: &OwnProfile| {
        let p = &own.profile;
        (p.user.username.clone(), p.user.display_name.clone(), p.bio.clone(), p.status, p.status_text.clone())
    };
    key(a) == key(b)
}

impl Profile {
    /// A new photo, or none; the change still waiting goes first.
    fn save_photo(&mut self, png: Option<Vec<u8>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = &self.own else { return };
        let action = match self.session.store.profile_operation("avatar").ok().flatten() {
            Some(saved) if saved.phase == "failed" => Action::Discard("avatar", saved.command.id().to_owned()),
            Some(_) => Action::Resume("avatar"),
            None => Action::Change(ProfileOperation::Avatar {
                input: AvatarCommand {
                    operation_id: rv_core::native::room_operation_id(),
                    expected_revision: own.profile.revision.clone(),
                },
                upload: png.map(|bytes| AvatarUpload::from_bytes("image/png".into(), &bytes)),
            }),
        };
        self.submit(action, |_, _, _| {}, window, cx);
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let photo = self.profile.update(cx, |profile, cx| profile.photo(window, cx));
        let profile = self.profile.read(cx);
        let phase = |slot: usize| profile.waiting[slot].as_ref().map(|saved| saved.phase.as_str());
        let label = |slot: usize, free: &'static str| match phase(slot) {
            Some("failed") => t("profile.discard"),
            Some(_) => t("profile.resume"),
            None => t(free),
        };
        let (busy, held, photo_held) = (profile.busy, phase(0).is_some(), phase(2).is_some());
        let (save, remove) = (label(0, "settings.save"), label(2, "settings.photo_remove"));
        let row = |id: &'static str, key: &str, input: &Entity<InputState>| {
            TextRow::new(id, t(key), input).disabled(held).on_enter(act(cx, Self::save))
        };
        form::page()
            .child(
                Group::new().child(
                    Row::new("photo", t("settings.photo"))
                        .prefix(photo)
                        .suffix(
                            flat_button("change", t("settings.photo_change"))
                                .disabled(busy || photo_held)
                                .on_click(cx.listener(|this, _, window, cx| this.change_photo(window, cx))),
                        )
                        .suffix(flat_button("remove", remove).disabled(busy).on_click(cx.listener(
                            |this, _, window, cx| {
                                this.profile.update(cx, |profile, cx| profile.save_photo(None, window, cx));
                            },
                        ))),
                ),
            )
            .child(
                Group::new()
                    .child(row("name", "settings.name", &self.name))
                    .child(row("username", "settings.username", &self.username))
                    .child(
                        TextRow::new("email", t("settings.email"), &self.email).readonly(t("profile.email_verified")),
                    )
                    .child(row("bio", "info.bio", &self.bio)),
            )
            .child(Group::new().child(ButtonRow::new("save", save, act(cx, Self::save)).suggested().disabled(busy)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_photo_is_shrunk_to_a_png_and_a_text_file_is_none() {
        let dir = std::env::temp_dir().join(format!("rv-photo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (picture, text) = (dir.join("wide.jpg"), dir.join("note.png"));
        image::RgbImage::from_pixel(1600, 400, image::Rgb([200, 30, 90])).save(&picture).unwrap();
        std::fs::write(&text, "not a picture").unwrap();
        let png = image::load_from_memory(&photo_png(&picture).unwrap()).unwrap();
        assert_eq!((png.width(), png.height()), (512, 128));
        assert!(photo_png(&text).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_values_stand_in_the_order_of_their_words() {
        let words = |values: Vec<Option<serde_json::Value>>| -> Vec<String> {
            values.into_iter().map(|v| v.unwrap().as_str().unwrap().to_owned()).collect()
        };
        assert_eq!(words(PRESENCES.iter().map(|v| serde_json::to_value(v).ok()).collect()), STATUSES);
        assert_eq!(words(NOTIFY.iter().map(|v| serde_json::to_value(v).ok()).collect()), NOTIFICATION_CHOICES);
    }
}
