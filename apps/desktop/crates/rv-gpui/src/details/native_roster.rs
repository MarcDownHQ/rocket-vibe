//! Who is in a Vibez room, a page at a time, and their roles for its owners.

use std::sync::Arc;

use gpui_kit::component::WindowExt;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::{ChangeRoomRole, NativeSession, RoomRole, room_operation_id};
use rv_desktop::i18n::t;
use rv_protocol::parity::RoomMember;

use super::native_rooms::error_key;
use crate::ui::Tasks;
use crate::{native_form as form, widgets};

const ROLES: [(RoomRole, &str); 3] =
    [(RoomRole::Member, "rooms.member"), (RoomRole::Moderator, "rooms.moderator"), (RoomRole::Owner, "rooms.owner")];

struct Entry {
    member: RoomMember,
    /// The role picked, given once it is applied.
    role: RoomRole,
}

struct Roster {
    session: Arc<NativeSession>,
    rid: String,
    /// The room as the information showed it: a page of another state is refused.
    revision: String,
    roles: bool,
    members: Vec<Entry>,
    /// What the server read them at, which a change of role is made on.
    read_at: String,
    next: Option<String>,
    busy: bool,
    status: Option<&'static str>,
    dialog: Option<DialogId>,
}

pub fn open<P: 'static>(
    parent: &Entity<P>,
    (session, rid): (Arc<NativeSession>, String),
    revision: String,
    roles: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| Roster {
        session,
        rid,
        revision,
        roles,
        members: Vec::new(),
        read_at: String::new(),
        next: None,
        busy: false,
        status: None,
        dialog: None,
    });
    let id = form::over(parent, t("rooms.members"), 540., &view, window, cx);
    view.update(cx, |view, cx| {
        view.dialog = Some(id);
        view.load(window, cx);
    });
}

impl Roster {
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = None;
        cx.notify();
        let (session, rid, after) = (self.session.clone(), self.rid.clone(), self.next.clone());
        let revision = self.revision.clone();
        let page = async move { session.room_members(&rid, after.as_deref(), Some(&revision)).await };
        cx.work_in(window, page, |this, page, _, cx| {
            this.busy = false;
            cx.notify();
            match page {
                Ok(page) => {
                    this.next = page.next;
                    this.read_at = page.revision;
                    this.members.extend(page.members.into_iter().map(|member| {
                        let role = member.role;
                        Entry { member, role }
                    }));
                }
                Err(error) => this.status = Some(error_key(error.code())),
            }
        });
    }

    fn apply(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.members.get(at).filter(|_| !self.busy) else { return };
        let input = ChangeRoomRole {
            operation_id: room_operation_id(),
            expected_revision: self.read_at.clone(),
            role: entry.role,
        };
        let (session, rid, user) = (self.session.clone(), self.rid.clone(), entry.member.user.id.clone());
        self.busy = true;
        self.status = None;
        cx.notify();
        let change = async move { session.change_room_role(&rid, &user, input).await };
        cx.work_in(window, change, |this, changed, window, cx| {
            this.busy = false;
            cx.notify();
            match changed {
                // The roster read before no longer holds: it closes, to be read again.
                Ok(()) => {
                    if let Some(dialog) = this.dialog.take() {
                        window.close_dialog_by_id(dialog, cx);
                    }
                }
                Err(error) => this.status = Some(error_key(error.code())),
            }
        });
    }

    fn row(&self, at: usize, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let user = &entry.member.user;
        let label = |role: &RoomRole| ROLES.iter().find(|(known, _)| known == role).map_or("", |(_, key)| t(key));
        let detail = if entry.member.disabled { t("rooms.disabled") } else { label(&entry.member.role) };
        let row = form::row(format!("{} · @{}", user.display_name, user.username), detail)
            .when(user.bot, |row| row.child(widgets::bot_badge()));
        if !self.roles || entry.member.disabled {
            return row.into_any_element();
        }
        let choices = ROLES.into_iter().enumerate().map(|(index, (role, key))| {
            let picked = role == entry.role;
            let pick = cx.listener(move |this, _, _, cx| {
                if let Some(entry) = this.members.get_mut(at) {
                    entry.role = role;
                    cx.notify();
                }
            });
            form::button(("role", at * ROLES.len() + index), t(key), !self.busy, pick)
                .when(picked, |button| button.primary())
        });
        let choices: Vec<_> = choices.collect();
        let changed = entry.role != entry.member.role;
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(row)
            .child(div().flex().flex_wrap().gap(px(6.)).children(choices).when(changed, |line| {
                line.child(form::button(
                    ("role-apply", at),
                    t("rooms.apply_role"),
                    !self.busy,
                    cx.listener(move |this, _, window, cx| this.apply(at, window, cx)),
                ))
            }))
            .into_any_element()
    }
}

impl Render for Roster {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = self.members.iter().enumerate().map(|(at, entry)| self.row(at, entry, cx)).collect();
        form::body("native-room-roster").children(self.status.map(|key| form::failure(t(key)))).children(rows).when(
            self.next.is_some(),
            |body| {
                body.child(form::button(
                    "roster-more",
                    t("rooms.more"),
                    !self.busy,
                    cx.listener(|this, _, window, cx| this.load(window, cx)),
                ))
            },
        )
    }
}
