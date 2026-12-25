//! Details on demand: a room's information, a person's profile, and search
//! in the room's messages.

mod members;
mod profile;
mod room_avatar;
mod room_settings;
mod search;

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::info::RoomInfo;
use rv_core::media::{AvatarTarget, avatar_path};
use rv_core::members::{EditableSettings, RoomSettings};
use rv_core::native::NativeSession;
use rv_core::native::store::StoreChange;
use rv_core::provider::Chat;
use rv_core::session::{Connection, Session, SessionEvent};
use rv_desktop::i18n::{t, tn};
use rv_desktop::on_tokio;
use tokio::sync::broadcast::{Receiver, error::RecvError};

use crate::assets::icon;
use crate::chat::{ChatPage, OpenRoom};
use crate::markdown_view::{BODY, Texts};
use crate::media::{self, Provider};
use crate::rich::Body;
use crate::room_notifications::{self, RoomNotifications};
use crate::style::{self, fs};
use crate::ui::{self, Tasks};
use crate::widgets::{self, TileSize};
use crate::{panels, room_row, translation};

pub use profile::profile;
pub use search::search;

const WIDTH: f32 = 420.;

/// The column every one of these dialogs stands in.
fn page(id: &'static str, height: f32, scroll: &ScrollHandle, content: Div) -> Div {
    panels::column(height).child(panels::scroll(
        id,
        scroll,
        content.flex().flex_col().gap(px(8.)).px(px(6.)).pb(px(12.)),
    ))
}

fn middle(child: impl IntoElement) -> Div {
    div().w_full().flex().justify_center().child(child)
}

/// "Media and files" and "Export chat", asked of the page while it still
/// shows the same account.
fn files(page: &WeakEntity<ChatPage>, chat: &Chat, rid: &str) -> [Div; 2] {
    let button = |id: &'static str, picture: IconName, label: &'static str| {
        ui::action_button(id, label).flex().items_center().gap(px(8.)).child(icon(picture).size(px(16.)))
    };
    type Show = fn(&mut ChatPage, &str, &mut Window, &mut Context<ChatPage>);
    let run = |show: Show| {
        let (page, chat, rid) = (page.clone(), chat.clone(), rid.to_owned());
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                if page.shows(&chat) {
                    show(page, &rid, window, cx);
                }
            });
        }
    };
    [
        middle(
            button("room-gallery", IconName::Images, t("gallery.title"))
                .on_click(run(|page, rid, window, cx| page.show_room_files(rid, false, window, cx))),
        )
        .mt(px(8.)),
        middle(
            button("room-export", IconName::Download, t("export.action"))
                .on_click(run(|page, rid, window, cx| page.show_export(rid, window, cx))),
        ),
    ]
}

/// What a room's information says of it, read once per answer.
struct Facts {
    line: String,
    texts: Vec<(&'static str, Vec<Body>)>,
}

fn facts_line(info: &RoomInfo) -> String {
    let mut facts = vec![
        t(match info.kind.as_str() {
            "d" => "native.direct",
            "p" => "info.private",
            _ => "info.public",
        })
        .to_owned(),
    ];
    if let Some(n) = info.members {
        facts.push(tn("info.members", n));
    }
    for (flag, key) in [
        (info.read_only, "info.read_only"),
        (info.encrypted, "info.encrypted"),
        (info.archived, "info.archived"),
        (info.default, "info.default"),
    ] {
        if flag {
            facts.push(t(key).to_owned());
        }
    }
    facts.join(" · ")
}

impl Facts {
    fn of(info: &RoomInfo, chat: &Chat) -> Self {
        let me = &chat.info().username;
        let texts = [
            (&info.topic, "info.topic"),
            (&info.announcement, "info.announcement"),
            (&info.description, "info.description"),
        ];
        let texts = texts
            .into_iter()
            .filter_map(|(text, key)| Some((key, panels::said(None, Some(text.as_deref()?), me, Some(chat)))))
            .collect();
        Facts { line: facts_line(info), texts }
    }

    fn draw(&self, chat: &Chat, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let mut lines = vec![panels::centered(self.line.clone()).into_any_element()];
        for (key, bodies) in &self.texts {
            lines.push(panels::section(t(key)).into_any_element());
            lines.extend(Texts::loose(*key, Some(chat.clone())).bodies(bodies, BODY, window, cx));
        }
        if self.texts.is_empty() {
            lines.push(panels::centered(t("info.nothing")).into_any_element());
        }
        lines
    }
}

/// Waits for something to change on a Vibez account: a burst counts once.
/// False once the account is gone.
async fn changed(changes: &mut Receiver<StoreChange>, events: &mut Receiver<()>) -> bool {
    let closed = tokio::select! {
        change = changes.recv() => matches!(change, Err(RecvError::Closed)),
        event = events.recv() => matches!(event, Err(RecvError::Closed)),
    };
    while changes.try_recv().is_ok() || events.try_recv().is_ok() {}
    !closed
}

/// What my roles let me do in a room.
#[derive(Default)]
struct Rights {
    invite: bool,
    members: bool,
    edit: bool,
    settings: Option<EditableSettings>,
}

struct RoomPanel {
    page: WeakEntity<ChatPage>,
    session: Arc<Session>,
    chat: Chat,
    rid: String,
    name: String,
    kind: String,
    /// The room can host a discussion.
    discussions: bool,
    photo: Option<String>,
    loading: bool,
    /// The last answer; none when the room could not be read.
    info: Option<RoomInfo>,
    facts: Option<Facts>,
    rights: Rights,
    avatar: Option<Entity<room_avatar::RoomAvatar>>,
    notifications: Option<Entity<RoomNotifications>>,
    translation: Option<AnyView>,
    invite: Option<String>,
    inviting: bool,
    scroll: ScrollHandle,
    _avatars: Option<Task<()>>,
}

/// Channel or group: its name, flags, members and texts from `rooms.info`,
/// the members list and the texts' editor as my roles allow, its own
/// notifications, an invite link for those who may create one, and a new
/// discussion when the room can host one.
pub fn room_info(
    page: &mut ChatPage,
    session: &Arc<Session>,
    room: &OpenRoom,
    window: &mut Window,
    cx: &mut Context<ChatPage>,
) {
    let Some(chat) = page.chat.clone() else { return };
    let discussions = session.discussions_available() && !room.encrypted && !room.locked();
    let page = cx.weak_entity();
    let view = cx.new(|cx| {
        let mut view = RoomPanel {
            page,
            session: session.clone(),
            chat,
            rid: room.rid.clone(),
            name: room.name.clone(),
            kind: room.kind.clone(),
            discussions,
            photo: room.avatar.clone(),
            loading: true,
            info: None,
            facts: None,
            rights: Rights::default(),
            avatar: None,
            notifications: room_notifications::group(session, &room.rid, cx),
            translation: translation::room_controls(&session.info, &room.rid, cx),
            invite: None,
            inviting: false,
            scroll: ScrollHandle::new(),
            _avatars: None,
        };
        if session.members_available(&room.rid) {
            view.follow_photo(cx);
        }
        view.load(cx);
        view
    });
    ui::dialog(t("info.room"), WIDTH, view, window, cx);
}

impl RoomPanel {
    /// Rocket.Chat publishes its avatar etag after accepting the upload: the
    /// open dialog follows that event instead of keeping an early placeholder.
    fn follow_photo(&mut self, cx: &mut Context<Self>) {
        self.read_photo();
        let mut events = self.session.events();
        self._avatars = Some(cx.spawn(async move |this, cx| {
            loop {
                match events.recv().await {
                    Ok(SessionEvent::Avatar) | Err(RecvError::Lagged(_)) => {}
                    Ok(SessionEvent::Expired) | Err(RecvError::Closed) => return,
                    Ok(_) => continue,
                }
                let read = this.update(cx, |this, cx| {
                    this.read_photo();
                    cx.notify();
                });
                if read.is_err() {
                    return;
                }
            }
        }));
    }

    fn read_photo(&mut self) {
        if let Some(room) = self.session.store.rooms().into_iter().find(|room| room.rid == self.rid) {
            self.photo = Some(avatar_path(AvatarTarget::Room(&self.rid), room.avatar_etag.as_deref()));
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let (session, rid) = (self.session.clone(), self.rid.clone());
        cx.work(
            async move {
                let info = session.room_info(&rid).await;
                let rights = Rights {
                    invite: session.can_invite(&rid).await,
                    members: session.members_available(&rid),
                    edit: session.can_edit_room(&rid).await,
                    settings: session.editable_settings(&rid).await,
                };
                (info, rights)
            },
            |this, (info, rights), cx| {
                this.loading = false;
                this.show(info.ok());
                if rights.members && rights.edit && this.info.is_some() {
                    this.avatar = Some(room_avatar::controls(this.chat.clone(), &this.rid, cx));
                }
                this.rights = rights;
                cx.notify();
            },
        );
    }

    fn show(&mut self, info: Option<RoomInfo>) {
        self.facts = info.as_ref().map(|info| Facts::of(info, &self.chat));
        self.info = info;
    }

    /// The room read again after its texts changed: facts, texts and count.
    fn reload(&mut self, cx: &mut Context<Self>) {
        let (session, rid) = (self.session.clone(), self.rid.clone());
        cx.work(async move { session.room_info(&rid).await }, |this, info, cx| {
            if let Ok(info) = info {
                this.show(Some(info));
                cx.notify();
            }
        });
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(before), Some(editable)) = (self.info.as_ref().map(RoomSettings::of), self.rights.settings) else {
            return;
        };
        let this = cx.weak_entity();
        let saved = move |cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.reload(cx));
        };
        room_settings::edit(self.session.clone(), &self.rid, before, editable, saved, window, cx);
    }

    /// The members list; a person's profile opens over it.
    fn open_members(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (page, chat) = (self.page.clone(), self.chat.clone());
        let profile = move |username: &str, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                if page.shows(&chat) {
                    page.show_profile(username, false, window, cx);
                }
            });
        };
        members::open(self.chat.clone(), self.session.clone(), &self.rid, profile, window, cx);
    }

    /// `findOrCreateInvite` (7 days, any number of uses), then the direct
    /// link, copied. Asking again copies the same one.
    fn ask_invite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(link) = &self.invite {
            cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
            return ui::toast(t("invite.copied"), window, cx);
        }
        if std::mem::replace(&mut self.inviting, true) {
            return;
        }
        cx.notify();
        let (session, rid) = (self.session.clone(), self.rid.clone());
        cx.work_in(window, async move { session.invite_link(&rid).await }, |this, link, window, cx| {
            this.inviting = false;
            match link {
                Ok(link) => {
                    this.invite = Some(link);
                    this.ask_invite(window, cx);
                }
                Err(e) => {
                    eprintln!("Invite link not created: {e}");
                    ui::toast(t("invite.failed"), window, cx);
                }
            }
            cx.notify();
        });
    }

    fn start_discussion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        let (rid, chat) = (self.rid.clone(), self.chat.clone());
        let _ = self.page.update(cx, |page, cx| {
            if page.shows(&chat) && page.current_rid().as_deref() == Some(&rid) {
                page.start_discussion(None, window, cx);
            }
        });
    }

    fn members_row(&self, cx: &mut Context<Self>) -> Div {
        let count = self.info.as_ref().and_then(|info| info.members);
        let title = count.map_or_else(|| t("members.title").to_owned(), |n| tn("members.count", n));
        panels::boxed().mt(px(8.)).child(
            link("room-members", title.clone())
                .child(icon(IconName::Users).size(px(17.)))
                .child(div().flex_1().min_w_0().truncate().child(title))
                .child(icon(IconName::ChevronRight).size(px(16.)).text_color(rgb(style::MUTED)))
                .on_click(cx.listener(|this, _, window, cx| this.open_members(window, cx))),
        )
    }

    fn invite_group(&self, cx: &mut Context<Self>) -> Div {
        div()
            .mt(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(panels::heading(t("invite.title")))
            .child(panels::sub(t("invite.hint")).text_size(fs(13.)))
            .child(
                panels::boxed().mt(px(6.)).child(
                    link("room-invite", t("invite.create"))
                        .when(self.inviting, |row| row.opacity(0.5))
                        .child(div().flex_1().min_w_0().child(t("invite.create")).children(self.invite.clone().map(
                            |link| {
                                div()
                                    .truncate()
                                    .text_size(fs(12.5))
                                    .font_weight(style::REGULAR)
                                    .text_color(rgb(style::MUTED))
                                    .child(link)
                            },
                        )))
                        .when(self.invite.is_some(), |row| {
                            row.child(icon(IconName::Copy).size(px(16.)).text_color(rgb(style::MUTED)))
                                .tooltip(ui::tip(t("invite.copy")))
                        })
                        .on_click(cx.listener(|this, _, window, cx| this.ask_invite(window, cx))),
                ),
            )
    }
}

/// A row of a box that opens something.
fn link(id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.into())
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .py(px(12.))
        .cursor_pointer()
        .text_size(fs(14.))
        .font_weight(style::SEMIBOLD)
        .hover(|row| row.bg(rgb(style::RAISED)))
}

impl Render for RoomPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let photo = self
            .photo
            .as_deref()
            .and_then(|path| media::image(&Provider::RocketChat(self.session.clone()), path, window, cx));
        let mut content = div()
            .child(middle(room_row::tile(&self.name, &self.kind, false, TileSize::Profile, photo)))
            .child(panels::title(self.name.clone()))
            .children(self.translation.clone());
        content = match &self.facts {
            _ if self.loading => content.child(panels::loading()),
            Some(facts) => content.children(facts.draw(&self.chat, window, cx)),
            None => content.child(panels::centered(t("info.failed"))),
        };
        content = content.children(files(&self.page, &self.chat, &self.rid));
        if !self.loading {
            let edit = self.rights.settings.is_some() && self.info.is_some();
            content = content
                .when(self.rights.members, |content| content.child(self.members_row(cx)))
                .children(self.avatar.clone())
                .when(edit, |content| {
                    content.child(
                        middle(
                            Button::new("room-settings-edit")
                                .label(t("room_settings.edit"))
                                .on_click(cx.listener(|this, _, window, cx| this.edit(window, cx))),
                        )
                        .mt(px(8.)),
                    )
                })
                .children(self.notifications.clone())
                .when(self.rights.invite, |content| content.child(self.invite_group(cx)))
                .when(self.discussions, |content| {
                    content.child(
                        middle(
                            Button::new("new-discussion")
                                .label(t("discussion.new"))
                                .on_click(cx.listener(|this, _, window, cx| this.start_discussion(window, cx))),
                        )
                        .mt(px(8.)),
                    )
                });
        }
        page("room-info", 500., &self.scroll, content)
    }
}

/// The same dialog for a Vibez room, live while it is open.
struct NativePanel {
    page: WeakEntity<ChatPage>,
    session: Arc<NativeSession>,
    chat: Chat,
    rid: String,
    membership: Option<String>,
    dialog: Option<DialogId>,
    shown: Option<NativeShown>,
    failed: bool,
    translation: Option<AnyView>,
    scroll: ScrollHandle,
    _follow: Task<()>,
}

struct NativeShown {
    details: rv_core::native::RoomDetails,
    info: RoomInfo,
    facts: Facts,
    /// What was true of the room then: the same again needs no new read.
    version: Version,
}

/// The room's revision, what I asked of it, my own state, my favorite.
type Version = (String, Option<(String, bool, Option<String>)>, Option<String>, Option<String>);

enum Read {
    /// The room, or my place in it, is gone.
    Gone,
    Same,
    Again(Version),
}

/// A room removal or an account switch closes the dialog.
pub fn native_room_info(
    page: &mut ChatPage,
    session: &Arc<NativeSession>,
    rid: &str,
    window: &mut Window,
    cx: &mut Context<ChatPage>,
) {
    let Some(chat) = page.chat.clone() else { return };
    let page = cx.weak_entity();
    let view = cx.new(|cx| {
        let (mut changes, mut events) = (session.store.changes(), session.events());
        let follow = cx.spawn_in(window, async move |this: WeakEntity<NativePanel>, cx| {
            loop {
                let Ok(ask) = this.update_in(cx, NativePanel::ask) else { return };
                if let Some((version, details)) = ask {
                    let details = match details {
                        Some(details) => Some(details),
                        None => {
                            let Ok((session, rid)) =
                                this.read_with(cx, |this, _| (this.session.clone(), this.rid.clone()))
                            else {
                                return;
                            };
                            on_tokio(async move { session.room_details(&rid).await }).await.ok()
                        }
                    };
                    let shown = this.update_in(cx, |this, window, cx| this.show(version, details, window, cx));
                    if shown.is_err() {
                        return;
                    }
                }
                if !changed(&mut changes, &mut events).await {
                    let _ = this.update_in(cx, |this, window, cx| this.close(window, cx));
                    return;
                }
            }
        });
        NativePanel {
            page,
            session: session.clone(),
            chat,
            rid: rid.to_owned(),
            membership: membership(session, rid),
            dialog: None,
            shown: None,
            failed: false,
            translation: translation::room_controls(&session.info, rid, cx),
            scroll: ScrollHandle::new(),
            _follow: follow,
        }
    });
    let dialog = ui::dialog(t("info.room"), WIDTH, view.clone(), window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

fn membership(session: &NativeSession, rid: &str) -> Option<String> {
    session.store.read_state(rid).ok().flatten().and_then(|state| state.membership_version)
}

impl NativePanel {
    fn read(&self) -> Read {
        let room = self.session.store.rooms().ok().and_then(|rooms| rooms.into_iter().find(|r| r.id == self.rid));
        let Some(room) =
            room.filter(|_| !self.session.is_closed() && membership(&self.session, &self.rid) == self.membership)
        else {
            return Read::Gone;
        };
        let store = &self.session.store;
        let favorite = store.favorite_intent(&self.rid).ok().flatten();
        let intention = store.room_operation(&self.rid).ok().flatten();
        let version = (
            room.revision,
            intention.map(|saved| (saved.command.id().to_owned(), saved.failed, saved.error)),
            room.read_state.map(|state| state.revision),
            favorite.map(|f| format!("{}:{:?}:{:?}", f.input.operation_id, f.phase, f.error)),
        );
        if self.shown.as_ref().is_some_and(|shown| shown.version == version) {
            return Read::Same;
        }
        Read::Again(version)
    }

    /// What to read next: nothing when what is shown is still true, the
    /// details kept when the server is out of reach.
    fn ask(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Version, Option<rv_core::native::RoomDetails>)> {
        let version = match self.read() {
            Read::Gone => {
                self.close(window, cx);
                return None;
            }
            Read::Same => return None,
            Read::Again(version) => version,
        };
        if self.session.status().connection == Connection::Online {
            return Some((version, None));
        }
        let kept = self.shown.as_ref().map(|shown| &shown.details).filter(|kept| kept.room.revision == version.0);
        if kept.is_none() {
            self.show(version, None, window, cx);
            return None;
        }
        Some((version, kept.cloned()))
    }

    fn show(
        &mut self,
        version: Version,
        details: Option<rv_core::native::RoomDetails>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.read(), Read::Gone) {
            return self.close(window, cx);
        }
        self.failed = details.is_none();
        self.shown = details.map(|details| {
            let info = rv_core::info::native_room_info(details.clone());
            let facts = Facts::of(&info, &self.chat);
            NativeShown { details, info, facts, version }
        });
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.take() {
            window.close_dialog_by_id(dialog, cx);
        }
    }

    fn invite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (session, rid) = (self.session.clone(), self.rid.clone());
        let _ = self.page.update(cx, |page, cx| {
            if page.shows_native(&session) && page.current_rid().as_deref() == Some(&rid) {
                page.native_conversation(true, window, cx);
            }
        });
    }
}

impl Render for NativePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.shown {
            Some(NativeShown { details, info, facts, .. }) => {
                let photo = self
                    .session
                    .room_avatars_available()
                    .then(|| format!("room:{}:{}", self.rid, details.room.revision))
                    .and_then(|id| widgets::native_photo(&self.chat, &id, window, cx));
                div()
                    .child(middle(room_row::tile(&info.name, &info.kind, false, TileSize::Profile, photo)))
                    .child(panels::title(info.name.clone()))
                    .children(facts.draw(&self.chat, window, cx))
                    .children(self.translation.clone())
                    .children(files(&self.page, &self.chat, &self.rid))
                    .when(details.permissions.invite, |content| {
                        content.child(
                            Button::new("native-invite")
                                .label(t("native.invite"))
                                .on_click(cx.listener(|this, _, window, cx| this.invite(window, cx))),
                        )
                    })
            }
            None if self.failed => div().child(panels::centered(t("info.failed"))),
            None => div().child(panels::loading()),
        };
        page("native-room-info", 600., &self.scroll, content)
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn room(kind: &str, members: Option<i64>, closed: bool) -> RoomInfo {
        RoomInfo {
            id: "r".into(),
            name: "room".into(),
            kind: kind.into(),
            topic: None,
            description: None,
            announcement: None,
            members,
            read_only: closed,
            encrypted: false,
            archived: closed,
            default: false,
        }
    }

    #[test]
    fn a_room_says_what_it_is_then_its_flags() {
        let expected = [t("info.private"), t("info.read_only"), t("info.archived")].join(" · ");
        assert_eq!(facts_line(&room("p", None, true)), expected);
        let expected = format!("{} · {}", t("info.public"), tn("info.members", 3));
        assert_eq!(facts_line(&room("c", Some(3), false)), expected);
    }
}
