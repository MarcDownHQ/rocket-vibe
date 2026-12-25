//! A Rocket.Chat channel's or group's members, from its information
//! dialog: read from the server (`rv_core::members`), owners and moderators
//! first, searched by the server, a page of 50 more at the bottom. A row
//! opens the profile; its menu (or a right click) gives or takes a room role
//! and removes the person, as my roles allow. The list is not live: a
//! change made here updates its row.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::members::{self, Member, MemberAction, MemberList, MemberRights};
use rv_core::provider::Chat;
use rv_core::session::Session;
use rv_desktop::i18n::{t, tf, tn};

use super::WIDTH;
use crate::panels::{self, Go};
use crate::style::{self, fs, readable};
use crate::ui::{self, MenuItem, Pressable, Tasks};
use crate::widgets::{self, TileSize};

struct Members {
    chat: Chat,
    session: Arc<Session>,
    rid: String,
    list: MemberList,
    rights: MemberRights,
    field: Entity<InputState>,
    filter: String,
    /// A new search drops a page still on its way for the old one.
    generation: u64,
    loading: bool,
    /// The first page was refused.
    failed: bool,
    /// The person a change is on its way for.
    busy: Option<String>,
    profile: Go,
    scroll: ScrollHandle,
}

pub fn open(
    chat: Chat,
    session: Arc<Session>,
    rid: &str,
    profile: impl Fn(&str, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let field = panels::field(t("members.search"), window, cx);
    let view = cx.new(|cx| {
        cx.subscribe(&field, |this: &mut Members, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.typed(cx);
            }
        })
        .detach();
        // My rights first, so the first rows already carry their menus.
        let (asked, room) = (session.clone(), rid.to_owned());
        cx.work(async move { asked.member_rights(&room).await }, |this: &mut Members, rights, cx| {
            this.rights = rights;
            this.reload(cx);
        });
        Members {
            chat,
            session,
            rid: rid.to_owned(),
            list: MemberList::default(),
            rights: MemberRights::default(),
            field: field.clone(),
            filter: String::new(),
            generation: 0,
            loading: true,
            failed: false,
            busy: None,
            profile: std::rc::Rc::new(profile),
            scroll: ScrollHandle::new(),
        }
    });
    let shown = view.clone();
    ui::dialog_titled(move |cx| shown.read(cx).title(), WIDTH, view, window, cx);
    field.update(cx, |field, cx| field.focus(window, cx));
}

impl Members {
    /// The title counts the members while no search narrows them.
    fn title(&self) -> SharedString {
        if self.filter.is_empty() && !self.list.members.is_empty() {
            tn("members.count", i64::from(self.list.total)).into()
        } else {
            t("members.title").into()
        }
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let filter = self.field.read(cx).value().trim().to_owned();
        if filter == self.filter {
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        cx.later(members::SEARCH_DELAY_MS.into(), move |this, cx| {
            if this.generation == generation {
                this.filter = filter;
                this.reload(cx);
            }
        });
    }

    /// The first page for the search, replacing what is shown.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.list = MemberList::default();
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.read(0, cx);
    }

    fn read(&mut self, offset: u32, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        (self.loading, self.failed) = (true, false);
        cx.notify();
        let (session, rid, filter) = (self.session.clone(), self.rid.clone(), self.filter.clone());
        cx.work(async move { session.room_members(&rid, &filter, offset).await }, move |this, page, cx| {
            if this.generation != generation {
                return;
            }
            this.loading = false;
            match page {
                Ok(page) if offset == 0 => this.list = MemberList::first(page),
                Ok(page) => {
                    this.list.append(page);
                }
                Err(e) => {
                    eprintln!("Members not read: {e}");
                    this.failed = true;
                }
            }
            cx.notify();
        });
    }

    fn menu(&self, member: &Member, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let items =
            members::member_actions(self.rights, member, &self.session.info.user_id).into_iter().map(|action| {
                let (this, member) = (cx.weak_entity(), member.clone());
                let item = MenuItem::plain(t(action.label_key()), move |window, cx| {
                    let _ = this.update(cx, |this, cx| this.act(&member, action, window, cx));
                });
                if action == MemberAction::Remove { item.danger() } else { item }
            });
        ui::menu(at, items.collect(), window, cx);
    }

    /// Runs `action` on a member: a removal asks first.
    fn act(&mut self, member: &Member, action: MemberAction, window: &mut Window, cx: &mut Context<Self>) {
        if action != MemberAction::Remove {
            return self.run(member, action, window, cx);
        }
        let (this, target) = (cx.weak_entity(), member.clone());
        ui::confirm(
            tf("members.remove_title", &[("name", member.shown_name())]),
            t("members.remove_body"),
            t("members.remove"),
            true,
            move |window, cx| {
                let _ = this.update(cx, |this, cx| this.run(&target, action, window, cx));
            },
            window,
            cx,
        );
    }

    /// Sends the change, then shows it on the row (or takes the row away);
    /// a refusal says why.
    fn run(&mut self, member: &Member, action: MemberAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let id = member.id.clone();
        self.busy = Some(id.clone());
        cx.notify();
        let (session, rid, asked) = (self.session.clone(), self.rid.clone(), id.clone());
        cx.work_in(
            window,
            async move {
                match action {
                    MemberAction::Role(role, put) => session.set_member_role(&rid, &asked, role, put).await,
                    MemberAction::Remove => session.remove_member(&rid, &asked).await,
                }
            },
            move |this, done, window, cx| {
                this.busy = None;
                match (done, action) {
                    (Ok(()), MemberAction::Role(role, put)) => {
                        this.list.set_role(&id, role, put);
                    }
                    (Ok(()), MemberAction::Remove) => {
                        this.list.remove(&id);
                    }
                    (Err(e), _) => {
                        eprintln!("Member change refused: {e}");
                        ui::toast(t(members::error_key(&e)), window, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    fn row(&self, member: &Member, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let photo = widgets::person_photo(&self.chat, &member.username, member.avatar_etag.as_deref(), window, cx);
        let tile = widgets::tile(&member.username, widgets::initial(member.shown_name()), TileSize::Room, false, photo);
        let presence = self.session.presence(&member.id).or(member.presence);
        let actions = !members::member_actions(self.rights, member, &self.session.info.user_id).is_empty();
        let (profile, username) = (self.profile.clone(), member.username.clone());
        let (pressed, clicked) = (member.clone(), member.clone());
        div()
            .id(SharedString::from(format!("member-{}", member.id)))
            .pressable(Role::Button)
            .aria_label(member.shown_name().to_owned())
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .pl(px(12.))
            .pr(px(8.))
            .py(px(8.))
            .cursor_pointer()
            .hover(|row| row.bg(rgb(style::RAISED)))
            .when(self.busy.as_ref() == Some(&member.id), |row| row.opacity(0.5))
            .on_click(move |_, window, cx| profile(&username, window, cx))
            .when(actions, |row| {
                row.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.menu(&pressed, event.position, window, cx);
                    }),
                )
            })
            .child(widgets::with_presence(tile, presence, style::CARD))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(fs(14.5))
                            .font_weight(style::BOLD)
                            .child(readable(member.shown_name().to_owned())),
                    )
                    .child(panels::sub(format!("@{}", member.username)).truncate().text_size(fs(12.5))),
            )
            .children(member.role_keys().into_iter().map(|key| role_chip(t(key))))
            .when(actions, |row| {
                row.child(
                    ui::icon_button(
                        SharedString::from(format!("member-menu-{}", member.id)),
                        IconName::Ellipsis,
                        t("members.actions"),
                    )
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.menu(&clicked, event.position(), window, cx);
                    })),
                )
            })
    }
}

/// A role, beside or under a name.
pub fn role_chip(name: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px(px(10.))
        .py(px(2.))
        .rounded_full()
        .bg(rgb(style::BORDER))
        .text_size(fs(12.))
        .font_weight(style::BOLD)
        .child(readable(name.into()))
}

impl Render for Members {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let at_end = panels::near_end(&self.scroll);
        // Reaching the end again tries again what failed there.
        self.failed &= at_end;
        if self.list.has_more() && !self.loading && !self.failed && at_end {
            let offset = self.list.offset();
            cx.defer_in(window, move |this, _, cx| {
                if !this.loading && this.list.offset() == offset {
                    this.read(offset, cx);
                }
            });
        }
        let last = self.list.members.len().saturating_sub(1);
        let rows: Vec<_> = self
            .list
            .members
            .iter()
            .enumerate()
            .map(|(at, member)| {
                div().child(self.row(member, window, cx)).when(at < last, |row| row.child(panels::line()))
            })
            .collect();
        let none = rows.is_empty() && !self.loading;
        let content = div()
            .when(!rows.is_empty(), |content| content.child(panels::boxed().children(rows)))
            .when(self.loading, |content| content.child(panels::loading()))
            .when(none, |content| {
                content.child(panels::hint(t(if self.failed { "members.load_failed" } else { "members.none" })))
            });
        panels::column(500.).child(panels::search_box(&self.field, t("members.search"))).child(panels::scroll(
            "members",
            &self.scroll,
            content,
        ))
    }
}
