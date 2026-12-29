//! The rooms and the users of a server, searched, and an account's actions.

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use rv_core::admin::{AdminRoom, AdminUser, Product, RoomType};
use rv_desktop::i18n::tn;

use super::listing::{Listing, search, search_field};
use super::*;
use crate::assets::icon;
use crate::form::{self, ButtonRow};
use crate::widgets::Glyph;

struct Rooms {
    list: Entity<Listing<AdminRoom>>,
    query: Entity<InputState>,
}

pub(super) fn rooms(screen: Screen, window: &mut Window, cx: &mut App) -> AnyView {
    let list = Listing::new(
        &screen.admin,
        "admin.empty",
        |admin, after, text| Box::pin(async move { admin.rooms(after.as_deref(), &text).await }),
        cx,
    );
    let query = search(&list, t("admin.search_rooms"), window, cx);
    cx.new(|cx| {
        cx.observe(&list, |_, _, cx| cx.notify()).detach();
        Rooms { list, query }
    })
    .into()
}

fn room_tile(room: &AdminRoom) -> Div {
    let (glyph, neutral): (Glyph, bool) = match room.kind {
        RoomType::Public => ("#".into(), false),
        RoomType::Private => (Glyph::Icon(IconName::Lock), true),
        RoomType::Direct => (widgets::initial(&room.name).into(), false),
        RoomType::Discussion => (Glyph::Icon(IconName::MessagesSquare), false),
    };
    widgets::tile(&room.name, glyph, TileSize::Message, neutral, None)
}

fn room_details(room: &AdminRoom) -> String {
    let mut details = vec![tn("admin.members", count(room.members)), tn("admin.message_count", count(room.messages))];
    details.extend(room.created_at.as_ref().map(|at| tf("admin.created", &[("date", &date(at))])));
    details.join(" · ")
}

impl Render for Rooms {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list.update(cx, |list, cx| {
            let rows: Vec<AnyElement> = list
                .items
                .iter()
                .enumerate()
                .map(|(at, room)| {
                    Row::new(("room", at), room.name.clone())
                        .subtitle(room_details(room))
                        .prefix(room_tile(room))
                        .when(room.read_only, |row| row.suffix(widgets::badge(t("admin.badge_read_only"), "read-only")))
                        .when(room.encrypted, |row| row.suffix(widgets::badge(t("admin.badge_encrypted"), "encrypted")))
                        .into_any_element()
                })
                .collect();
            Group::new().children(rows).children(list.tail("rooms", cx))
        });
        form::page().child(search_field(&self.query)).child(list)
    }
}

struct Users {
    screen: Screen,
    list: Entity<Listing<AdminUser>>,
    query: Entity<InputState>,
}

pub(super) fn users(screen: Screen, window: &mut Window, cx: &mut App) -> AnyView {
    let list = Listing::new(
        &screen.admin,
        "admin.empty",
        |admin, after, text| Box::pin(async move { admin.users(after.as_deref(), &text).await }),
        cx,
    );
    let query = search(&list, t("admin.search_users"), window, cx);
    cx.new(|cx| {
        cx.observe(&list, |_, _, cx| cx.notify()).detach();
        Users { screen, list, query }
    })
    .into()
}

impl Render for Users {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = &self.screen;
        let weak = self.list.downgrade();
        let list = self.list.update(cx, |list, cx| {
            let mut rows = Vec::new();
            for (at, user) in list.items.iter().enumerate() {
                let mut details = vec![format!("@{}", user.username), presence_text(user.status).to_owned()];
                details.extend(user.last_seen_at.as_ref().map(|at| tf("admin.last_seen", &[("date", &date(at))])));
                let tile = avatar(screen, &user.username, user.avatar.as_deref(), TileSize::Message, window, cx);
                let badges = [
                    (user.admin, "admin.badge_admin", "admin"),
                    (!user.active, "admin.badge_deactivated", "deactivated"),
                    (user.bot, "admin.badge_bot", "bot"),
                ];
                let (screen, weak, opened) = (screen.clone(), weak.clone(), user.clone());
                let mut row = Row::new(("user", at), shown_name(user))
                    .subtitle(details.join(" · "))
                    .prefix(widgets::with_presence(tile, Some(presence(user.status)), style::CARD));
                for (_, text, kind) in badges.into_iter().filter(|(shown, ..)| *shown) {
                    row = row.suffix(widgets::badge(t(text), kind));
                }
                rows.push(
                    row.suffix(icon(IconName::ChevronRight).size(px(16.)))
                        .on_click(move |_, cx| open_user(&screen, &weak, opened.clone(), cx))
                        .into_any_element(),
                );
            }
            Group::new().children(rows).children(list.tail("users", cx))
        });
        form::page().child(search_field(&self.query)).child(list)
    }
}

/// An account's actions: admin right, activation, deletion; none on mine.
struct UserPage {
    screen: Screen,
    user: AdminUser,
    list: WeakEntity<Listing<AdminUser>>,
    page: Option<PageId>,
}

fn open_user(screen: &Screen, list: &WeakEntity<Listing<AdminUser>>, user: AdminUser, cx: &mut App) {
    let page = cx.new(|_| UserPage { screen: screen.clone(), user, list: list.clone(), page: None });
    let id = screen.host.push(t("admin.cat.users"), page.clone(), cx);
    page.update(cx, |page, _| page.page = Some(id));
}

impl UserPage {
    fn done(&self) -> Option<Done> {
        let list = self.list.clone();
        Some(finish(&self.screen.host, self.page?, move |cx| {
            let _ = list.update(cx, |list, cx| list.reload(cx));
        }))
    }

    fn set_admin(&mut self, window: &Window, cx: &App) {
        let Some(done) = self.done() else { return };
        let (admin, user) = (self.screen.admin.clone(), self.user.clone());
        self.screen.host.work(
            async move { admin.set_admin(&user, !user.admin).await.map(|_| ()) },
            move |answer, window, cx| done(answer, window, cx),
            window,
            cx,
        );
    }

    fn set_active(&mut self, window: &mut Window, cx: &mut App) {
        let Some(done) = self.done() else { return };
        let (host, admin, user) = (self.screen.host.clone(), self.screen.admin.clone(), self.user.clone());
        let active = user.active;
        let work: Work = Rc::new(move |relinquish| {
            let (admin, user) = (admin.clone(), user.clone());
            Box::pin(async move { admin.set_active(&user, !user.active, relinquish).await.map(|_| ()) })
        });
        let run = move |window: &mut Window, cx: &mut App| relinquishing(&host, work.clone(), done.clone(), window, cx);
        if active {
            confirm(t("admin.deactivate"), t("admin.deactivate_body"), t("admin.deactivate"), true, run, window, cx);
        } else {
            run(window, cx);
        }
    }

    fn delete(&mut self, window: &mut Window, cx: &mut App) {
        let Some(done) = self.done() else { return };
        let (host, admin, user) = (self.screen.host.clone(), self.screen.admin.clone(), self.user.clone());
        let body = match admin.product() {
            Product::RocketChat => "admin.delete_user_body_rc",
            Product::Vibez => "admin.delete_user_body_vibez",
        };
        let work: Work = Rc::new(move |relinquish| {
            let (admin, user) = (admin.clone(), user.clone());
            Box::pin(async move { admin.delete_user(&user, relinquish).await })
        });
        confirm(
            t("admin.delete_user"),
            t(body),
            t("actions.delete"),
            true,
            move |window, cx| relinquishing(&host, work.clone(), done.clone(), window, cx),
            window,
            cx,
        );
    }
}

impl Render for UserPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let user = &self.user;
        let actions = if user.id == self.screen.admin.my_id() {
            Group::new().child(Row::new("yourself", t("admin.yourself")))
        } else {
            let promote = if user.admin { "admin.remove_admin" } else { "admin.make_admin" };
            let activation = if user.active { "admin.deactivate" } else { "admin.activate" };
            Group::new()
                // A bot is never an administrator (the server refuses, `bot_privilege`).
                .when(!user.bot || user.admin, |group| {
                    group.child(ButtonRow::new(
                        "set-admin",
                        t(promote),
                        form::act(cx, |this, window, cx| this.set_admin(window, cx)),
                    ))
                })
                .child(
                    ButtonRow::new(
                        "set-active",
                        t(activation),
                        form::act(cx, |this, window, cx| this.set_active(window, cx)),
                    )
                    .when(user.active, ButtonRow::danger),
                )
                .child(
                    ButtonRow::new(
                        "delete",
                        t("admin.delete_user"),
                        form::act(cx, |this, window, cx| this.delete(window, cx)),
                    )
                    .danger(),
                )
        };
        form::page().child(person_group(&self.screen, &self.user, window, cx)).child(actions)
    }
}
