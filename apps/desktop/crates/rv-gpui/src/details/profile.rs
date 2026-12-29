//! A person: by username, or by id. A Vibez profile follows its changes
//! while it is open; the others are read once.

use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogId;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::info::{Profile, local_time};
use rv_core::live::Presence;
use rv_core::provider::Chat;
use rv_core::rooms::Found;
use rv_desktop::i18n::{t, tf};
use rv_desktop::on_tokio;

use super::members::role_chip;
use super::{WIDTH, changed, files, middle, page};
use crate::admin::ReportTarget;
use crate::chat::ChatPage;
use crate::markdown_view::{BODY, Texts};
use crate::native_crypto;
use crate::panels;
use crate::rich::Body;
use crate::room_notifications::{self, RoomNotifications};
use crate::ui;
use crate::widgets::{self, TileSize};

struct Shown {
    profile: Profile,
    bio: Vec<Body>,
    /// The Vibez server's profile version, which moves when a profile changes there.
    version: Option<String>,
}

struct ProfilePanel {
    page: WeakEntity<ChatPage>,
    chat: Chat,
    key: String,
    by_id: bool,
    /// The direct conversation the profile was opened from.
    room: Option<String>,
    notifications: Option<Entity<RoomNotifications>>,
    translation: Option<AnyView>,
    shown: Option<Shown>,
    failed: bool,
    dialog: Option<DialogId>,
    scroll: ScrollHandle,
    _follow: Task<()>,
}

pub fn profile(
    page: &mut ChatPage,
    key: &str,
    by_id: bool,
    room: Option<&str>,
    window: &mut Window,
    cx: &mut Context<ChatPage>,
) {
    let Some(chat) = page.chat.clone() else { return };
    let page = cx.weak_entity();
    let view = cx.new(|cx| {
        let mut live = chat.native().map(|session| (session.store.changes(), session.events()));
        let follow = cx.spawn_in(window, async move |this: WeakEntity<ProfilePanel>, cx| {
            loop {
                let Ok(ask) = this.update_in(cx, ProfilePanel::ask) else { return };
                if let Some((chat, key, by_id)) = ask {
                    let found = on_tokio(async move { chat.profile(&key, by_id).await.ok() }).await;
                    if this.update_in(cx, |this, window, cx| this.show(found, window, cx)).is_err() {
                        return;
                    }
                }
                let Some((changes, events)) = &mut live else { return };
                if !changed(changes, events).await {
                    let _ = this.update_in(cx, |this, window, cx| this.close(window, cx));
                    return;
                }
            }
        });
        let notifications = room
            .and_then(|rid| Some((chat.legacy()?, rid)))
            .and_then(|(session, rid)| room_notifications::group(session, rid, cx));
        ProfilePanel {
            page,
            translation: room.and_then(|rid| crate::translation::room_controls(chat.clone(), rid, cx)),
            chat,
            key: key.to_owned(),
            by_id,
            room: room.map(str::to_owned),
            notifications,
            shown: None,
            failed: false,
            dialog: None,
            scroll: ScrollHandle::new(),
            _follow: follow,
        }
    });
    let dialog = ui::dialog(t("info.profile"), WIDTH, view.clone(), window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

impl ProfilePanel {
    /// The Vibez session was closed under the open dialog.
    fn closed(&self) -> bool {
        self.chat.native().is_some_and(|session| session.is_closed())
    }

    fn version(&self) -> Option<String> {
        self.chat.native().map(|session| session.profile_version())
    }

    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<(Chat, String, bool)> {
        if self.closed() {
            self.close(window, cx);
            return None;
        }
        if self.shown.as_ref().is_some_and(|shown| shown.version == self.version()) {
            return None;
        }
        Some((self.chat.clone(), self.key.clone(), self.by_id))
    }

    fn show(&mut self, found: Option<Profile>, window: &mut Window, cx: &mut Context<Self>) {
        if self.closed() {
            return self.close(window, cx);
        }
        self.failed = found.is_none();
        self.shown = found.map(|profile| {
            (self.key, self.by_id) = (profile.id.clone(), true);
            let me = &self.chat.info().username;
            let bio = profile.bio.as_deref().map(|bio| panels::said(None, Some(bio), me, Some(&self.chat)));
            Shown { bio: bio.unwrap_or_default(), version: self.version(), profile }
        });
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.take() {
            window.close_dialog_by_id(dialog, cx);
        }
    }

    /// Closes the profile, then runs with the page while it shows the same account.
    fn leave(
        &mut self,
        run: impl FnOnce(&mut ChatPage, &mut Window, &mut Context<ChatPage>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(window, cx);
        let chat = self.chat.clone();
        let _ = self.page.update(cx, |page, cx| {
            if page.shows(&chat) {
                run(page, window, cx);
            }
        });
    }

    fn found(&self) -> Option<Found> {
        let person = &self.shown.as_ref()?.profile;
        Some(Found::User { id: person.id.clone(), username: person.username.clone(), name: person.name.clone() })
    }

    fn presence(&self, person: &Profile) -> Option<Presence> {
        if !person.shows_presence() {
            return None;
        }
        self.chat.legacy().and_then(|session| session.presence(&person.id)).or(person.presence)
    }

    /// What can be done with someone else: write, call where the server
    /// calls, report where someone reads reports.
    fn actions(&self, cx: &mut Context<Self>) -> Div {
        let (calls, reports) = match &self.chat {
            Chat::Legacy(_) => (true, true),
            Chat::Native(session) => (session.voice_supported(), session.reports_supported()),
            Chat::WhatsApp(_) => (false, false),
        };
        div()
            .w_full()
            .mt(px(12.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(ui::action_button("profile-message", t("info.message")).on_click(cx.listener(
                        |this, _, window, cx| {
                            if let Some(found) = this.found() {
                                this.leave(|page, window, cx| page.go_to(found, window, cx), window, cx);
                            }
                        },
                    )))
                    .when(calls, |row| {
                        row.child(Button::new("profile-call").ghost().label(t("info.call")).on_click(cx.listener(
                            |this, _, window, cx| {
                                if let Some(found) = this.found() {
                                    this.leave(|page, window, cx| page.call_person(found, window, cx), window, cx);
                                }
                            },
                        )))
                    }),
            )
            .when(reports, |column| {
                column.child(Button::new("profile-report").ghost().label(t("report.user")).on_click(cx.listener(
                    |this, _, window, cx| {
                        let Some(id) = this.shown.as_ref().map(|shown| shown.profile.id.clone()) else { return };
                        this.leave(|page, window, cx| page.report(ReportTarget::User(id), window, cx), window, cx);
                    },
                )))
            })
    }

    fn card(&self, shown: &Shown, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let person = &shown.profile;
        let teams = self.chat.legacy().is_some_and(|session| session.info.teams.is_some());
        let by_id = teams || matches!(self.chat, Chat::WhatsApp(_));
        let key = if by_id { &person.id } else { &person.username };
        let photo = widgets::person_photo(&self.chat, key, person.avatar_etag.as_deref(), window, cx);
        let initial = widgets::initial(&person.username);
        let owner = person.bot_owner.as_ref().map(|owner| panels::sub(tf("bots.owner", &[("owner", owner)])));
        let presence = self.presence(person).map(|presence| {
            let name = t(&format!("presence.{}", presence.as_str()));
            let text = match &person.status_text {
                Some(status) => format!("{name} · {status}"),
                None => name.to_owned(),
            };
            middle(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(widgets::presence_dot(presence))
                    .child(panels::sub(text).min_w_0()),
            )
        });
        let time = person.utc_offset.map(|offset| local_time(offset, chrono::Utc::now()));
        div()
            .child(middle(widgets::tile(&person.username, initial, TileSize::Profile, false, photo)))
            .child(panels::title(person.name.clone().unwrap_or_else(|| person.username.clone())))
            .child(panels::centered(format!("@{}", person.username)))
            .when(person.bot, |card| {
                card.child(middle(div().flex().items_center().gap(px(6.)).child(widgets::bot_badge()).children(owner)))
            })
            .when(presence.is_none(), |card| card.children(person.status_text.clone().map(panels::centered)))
            .children(presence)
            .when(!person.roles.is_empty(), |card| {
                let roles = person.roles.iter().map(|role| role_chip(role.clone()));
                card.child(div().w_full().mt(px(4.)).flex().flex_wrap().justify_center().gap(px(6.)).children(roles))
            })
            .children(time.map(|time| panels::centered(tf("info.local_time", &[("time", &time)]))))
            .when(!shown.bio.is_empty(), |card| {
                let bio = Texts::loose("profile-bio", Some(self.chat.clone())).bodies(&shown.bio, BODY, window, cx);
                card.child(panels::section(t("info.bio"))).children(bio)
            })
            .children(self.room.iter().flat_map(|rid| files(&self.page, &self.chat, rid)))
            .children(self.notifications.clone())
            .children(self.chat.native().filter(|session| session.crypto_settings_supported() && !person.bot).map(
                // A bot never has a crypto device: no identity to compare.
                |session| native_crypto::profile_button(&cx.entity(), session.clone(), person.id.clone()),
            ))
            .when(person.id != self.chat.info().user_id, |card| card.child(self.actions(cx)))
    }
}

impl Render for ProfilePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.shown {
            Some(shown) => self.card(shown, window, cx),
            None if self.failed => div().child(panels::centered(t("info.failed"))),
            None => div().child(panels::loading()),
        };
        page("profile", 470., &self.scroll, content.children(self.translation.clone()))
    }
}
