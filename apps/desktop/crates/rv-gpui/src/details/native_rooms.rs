//! A Vibez room's information: what it is about, its picture and settings,
//! who is in it, and leaving it. It follows the room while it is open.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::input::{InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::store::RoomOperation;
use rv_core::native::{
    Error, LeaveRoom, NativeSession, RoomDetails, RoomKind, RoomRole, UpdateRoom, room_operation_id,
};
use rv_core::provider::Chat;
use rv_core::session::Connection;
use rv_desktop::i18n::{t, tn};
use tokio::sync::broadcast::error::RecvError;

use super::native_favorites::star;
use super::native_roster;
use crate::assets::icon;
use crate::chat::ChatPage;
use crate::chat_native::supports;
use crate::markdown_view::{BODY, Texts};
use crate::native_quote_cards::membership;
use crate::ui::{self, Tasks};
use crate::widgets::{self, TileSize};
use crate::{kept, native_crypto, native_form as form, panels, translation};

/// The largest picture a room takes.
const PICTURE_LIMIT: u64 = 2 * 1024 * 1024;

pub fn error_key(error: &str) -> &'static str {
    match error {
        "last_room_owner" => "rooms.last_owner",
        "revision_conflict" => "rooms.conflict",
        "room_action_pending" => "rooms.pending",
        "unsupported_feature" => "rooms.unavailable",
        "offline" => "rooms.command_offline",
        "bot_encrypted_room" | "crypto_bot_member" => rv_core::native::bots::error_key(error, 409),
        _ => "rooms.failed",
    }
}

/// What the information shows depends on: nothing else needs it read again.
#[derive(Clone, PartialEq)]
struct Key {
    revision: String,
    operation: Option<(String, bool, Option<String>)>,
    personal: Option<String>,
    favorite: Option<(String, String, Option<String>)>,
}

struct Info {
    page: WeakEntity<ChatPage>,
    session: Arc<NativeSession>,
    rid: String,
    /// My membership as the dialog opened: another one closes it.
    membership: Option<String>,
    shown: Option<Key>,
    details: Option<RoomDetails>,
    failed: bool,
    reading: bool,
    /// Something changed while the room was being read.
    stale: bool,
    busy: bool,
    status: Option<&'static str>,
    dialog: Option<DialogId>,
    translation: Option<AnyView>,
}

pub fn open(
    _: &mut ChatPage,
    session: &Arc<NativeSession>,
    rid: &str,
    window: &mut Window,
    cx: &mut Context<ChatPage>,
) {
    let (page, session, rid) = (cx.weak_entity(), session.clone(), rid.to_owned());
    let view = cx.new(|cx| Info::new(page, session, rid, window, cx));
    let id = ui::dialog(t("info.room"), 440., view.clone(), window, cx);
    view.update(cx, |view, cx| {
        view.dialog = Some(id);
        view.refresh(window, cx);
    });
}

/// Calls `Info::refresh` each time `receiver` has something new.
fn follow<T: Clone + Send + 'static>(
    mut receiver: tokio::sync::broadcast::Receiver<T>,
    window: &mut Window,
    cx: &mut Context<Info>,
) {
    cx.spawn_in(window, async move |this, cx| {
        while !matches!(receiver.recv().await, Err(RecvError::Closed)) {
            if this.update_in(cx, |this, window, cx| this.refresh(window, cx)).is_err() {
                return;
            }
        }
    })
    .detach();
}

impl Info {
    fn new(
        page: WeakEntity<ChatPage>,
        session: Arc<NativeSession>,
        rid: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        follow(session.store.changes(), window, cx);
        follow(session.events(), window, cx);
        Info {
            page,
            membership: membership(&session, &rid),
            translation: translation::room_controls(Chat::Native(session.clone()), &rid, cx),
            session,
            rid,
            shown: None,
            details: None,
            failed: false,
            reading: false,
            stale: false,
            busy: false,
            status: None,
            dialog: None,
        }
    }

    fn key(&self) -> Option<Key> {
        let rooms = self.session.store.rooms().ok()?;
        let room = rooms.into_iter().find(|room| room.id == self.rid)?;
        if self.session.is_closed() || membership(&self.session, &self.rid) != self.membership {
            return None;
        }
        let operation = self.session.store.room_operation(&self.rid).ok().flatten();
        let favorite = self.session.store.favorite_intent(&self.rid).ok().flatten();
        Some(Key {
            revision: room.revision,
            operation: operation.map(|saved| (saved.command.id().to_owned(), saved.failed, saved.error)),
            personal: room.read_state.map(|state| state.revision),
            favorite: favorite.map(|saved| (saved.input.operation_id, saved.phase, saved.error)),
        })
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.take() {
            window.close_dialog_by_id(dialog, cx);
        }
    }

    /// Reads the room again if something it shows changed.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.key() else { return self.close(window, cx) };
        if self.shown.as_ref() == Some(&key) {
            return;
        }
        if self.reading {
            self.stale = true;
            return;
        }
        if self.session.status().connection != Connection::Online {
            let known = self.details.as_ref().is_some_and(|details| details.room.revision == key.revision);
            self.failed = !known;
            self.shown = known.then_some(key);
            return cx.notify();
        }
        self.reading = true;
        let (session, rid) = (self.session.clone(), self.rid.clone());
        cx.work_in(window, async move { session.room_details(&rid).await }, move |this, details, window, cx| {
            this.reading = false;
            this.failed = details.is_err();
            if let Ok(details) = details {
                this.details = Some(details);
                this.shown = Some(key);
            }
            cx.notify();
            if std::mem::take(&mut this.stale) || this.key().is_none() {
                this.refresh(window, cx);
            }
        });
    }

    /// Runs what a button asked, one thing at a time, and says what refused it.
    fn submit<F, R>(
        &mut self,
        work: F,
        done: impl FnOnce(&mut Self, R, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) where
        F: Future<Output = Result<R, Error>> + Send + 'static,
        R: Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = None;
        cx.notify();
        cx.work_in(window, work, move |this, result, window, cx| {
            this.busy = false;
            match result {
                Ok(answer) => done(this, answer, window, cx),
                Err(error) => this.status = Some(error_key(error.code())),
            }
            cx.notify();
        });
    }

    /// Goes on with a change the server has not answered, or clears a refused one.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (session, rid) = (self.session.clone(), self.rid.clone());
        let Some(saved) = session.store.room_operation(&rid).ok().flatten() else { return };
        let work = async move {
            if !saved.failed {
                return session.resume_room_operation(&rid).await;
            }
            if session.dismiss_room_operation(&rid, saved.command.id()).await? {
                Ok(())
            } else {
                Err(Error::Protocol("room_action_pending"))
            }
        };
        self.submit(work, |_, (), _, _| {}, window, cx);
    }

    /// Takes refused settings back into the form, over the room as it is now.
    fn review(&mut self, input: UpdateRoom, window: &mut Window, cx: &mut Context<Self>) {
        let (session, rid, operation) = (self.session.clone(), self.rid.clone(), input.operation_id.clone());
        let work = async move {
            let fresh = session.room_details(&rid).await?;
            if fresh.permissions.change_settings && session.dismiss_room_operation(&rid, &operation).await? {
                Ok(fresh)
            } else {
                Err(Error::Protocol("room_action_pending"))
            }
        };
        self.submit(
            work,
            move |this, fresh, window, cx| {
                this.edit(UpdateRoom { expected_revision: fresh.revision, ..input }, window, cx);
            },
            window,
            cx,
        );
    }

    fn edit(&mut self, input: UpdateRoom, window: &mut Window, cx: &mut Context<Self>) {
        let (session, rid) = (self.session.clone(), self.rid.clone());
        let view = cx.new(|cx| Edit::new(session, rid, input, window, cx));
        let id = form::over(&cx.entity(), t("rooms.edit"), 480., &view, window, cx);
        view.update(cx, |view, _| view.dialog = Some(id));
    }

    fn leave(&mut self, revision: String, window: &mut Window, cx: &mut Context<Self>) {
        let info = cx.weak_entity();
        let run = move |window: &mut Window, cx: &mut App| {
            let _ = info.update(cx, |info, cx| {
                let (session, rid, revision) = (info.session.clone(), info.rid.clone(), revision.clone());
                let input = LeaveRoom { operation_id: room_operation_id(), expected_revision: revision };
                info.submit(async move { session.leave_room(&rid, input).await }, |_, (), _, _| {}, window, cx);
            });
        };
        ui::confirm(t("rooms.leave"), t("rooms.leave_body"), t("rooms.leave"), true, run, window, cx);
    }

    fn change_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("room_avatar.change").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                let (session, rid) = (this.session.clone(), this.rid.clone());
                this.busy = true;
                this.status = None;
                cx.notify();
                cx.work_in(window, async move { set_picture(&session, &rid, path).await }, |this, set, _, cx| {
                    this.busy = false;
                    this.status = Some(if set { "settings.saved" } else { "room_avatar.failed" });
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn header(&self, details: &RoomDetails, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let info = rv_core::info::native_room_info(details.clone());
        let chat = Chat::Native(self.session.clone());
        let photo =
            self.session.room_avatars_available().then(|| format!("room:{}:{}", self.rid, details.room.revision));
        let photo = photo.and_then(|id| widgets::native_photo(&chat, &id, window, cx));
        let glyph = if info.kind == "p" {
            widgets::Glyph::Icon(IconName::Lock)
        } else {
            widgets::Glyph::Text(widgets::initial(&info.name).into())
        };
        let kind = match info.kind.as_str() {
            "d" => "native.direct",
            "p" => "info.private",
            _ => "info.public",
        };
        let mut facts = vec![t(kind).to_owned()];
        facts.extend(info.members.map(|members| tn("info.members", members)));
        let flags = [
            (info.read_only, "info.read_only"),
            (info.encrypted, "info.encrypted"),
            (info.archived, "info.archived"),
            (info.default, "info.default"),
        ];
        facts.extend(flags.into_iter().filter(|(on, _)| *on).map(|(_, key)| t(key).to_owned()));
        let texts = [
            ("info.topic", info.topic),
            ("info.announcement", info.announcement),
            ("info.description", info.description),
        ];
        let me = &chat.info().username;
        let texts: Vec<Div> = texts
            .into_iter()
            .filter_map(|(key, text)| {
                let bodies = panels::said(None, Some(&text?), me, Some(&chat));
                let texts = Texts::loose(key, Some(chat.clone())).bodies(&bodies, BODY, window, cx);
                Some(div().child(form::section(t(key))).children(texts))
            })
            .collect();
        let bare = texts.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().justify_center().child(widgets::tile(
                &info.name,
                glyph,
                TileSize::Profile,
                false,
                photo,
            )))
            .child(form::title(info.name.clone()))
            .child(form::note(facts.join(" · ")).text_center())
            .children(texts)
            .when(bare, |header| header.child(form::note(t("info.nothing")).text_center()))
    }

    /// What is done with the room without changing it for anyone else.
    fn personal(&self, details: &RoomDetails, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = |act: fn(&mut ChatPage, &str, &mut Window, &mut Context<ChatPage>)| {
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                let rid = this.rid.clone();
                let _ = this.page.update(cx, |page, cx| act(page, &rid, window, cx));
            })
        };
        let mut rows = vec![
            form::button(
                "room-gallery",
                t("gallery.title"),
                true,
                open(|page, rid, window, cx| {
                    page.show_room_files(rid, true, window, cx);
                }),
            )
            .icon(icon(IconName::Images))
            .into_any_element(),
            form::button(
                "room-export",
                t("export.action"),
                true,
                open(|page, rid, window, cx| {
                    page.show_export(rid, window, cx);
                }),
            )
            .icon(icon(IconName::Download))
            .into_any_element(),
        ];
        if let Some(star) = star(&self.session, &self.rid) {
            rows.extend(star.note().map(|note| form::note(note).into_any_element()));
            let label = star.label();
            let press = cx.listener(move |this, _, _, cx| {
                this.status = star.press(&this.session, &this.rid).err();
                cx.notify();
            });
            rows.push(form::button("room-favorite", label, true, press).into_any_element());
        }
        if self.session.crypto_settings_supported() {
            let keys = native_crypto::room_button(&cx.entity(), self.session.clone(), self.rid.clone());
            rows.push(keys.into_any_element());
        }
        if details.permissions.invite {
            let invite = open(|page, rid, window, cx| {
                if page.current_rid().as_deref() == Some(rid) {
                    page.native_conversation(true, window, cx);
                }
            });
            rows.push(form::button("room-invite", t("native.invite"), true, invite).into_any_element());
        }
        rows
    }

    /// What changes the room, as my role allows; one change at a time.
    fn controls(&self, details: &RoomDetails, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let saved = self.session.store.room_operation(&self.rid).ok().flatten();
        let free = saved.is_none();
        let owner = details.permissions.role == RoomRole::Owner && details.room.kind != RoomKind::Direct;
        if free && owner && self.session.room_avatars_available() {
            let change = cx.listener(|this, _, window, cx| this.change_picture(window, cx));
            let button = form::button("room-picture", t("room_avatar.change"), !self.busy, change);
            rows.push(button.into_any_element());
        }
        if let Some(saved) = saved {
            let state = if saved.failed { "rooms.rejected" } else { "rooms.pending" };
            rows.push(form::note(t(state)).into_any_element());
            rows.extend(saved.error.as_deref().map(|error| form::failure(t(error_key(error))).into_any_element()));
            let settle = cx.listener(|this, _, window, cx| this.settle(window, cx));
            let label = t(if saved.failed { "rooms.clear" } else { "rooms.resume" });
            rows.push(form::button("room-settle", label, !self.busy, settle).into_any_element());
            if let RoomOperation::Settings { input } = saved.command
                && saved.failed
                && details.permissions.change_settings
            {
                let review = cx.listener(move |this, _, window, cx| this.review(input.clone(), window, cx));
                rows.push(form::button("room-review", t("rooms.review"), !self.busy, review).into_any_element());
            }
        }
        if details.permissions.change_settings && supports(&self.session, "room_settings") {
            let input = values(details, &self.session);
            let edit = cx.listener(move |this, _, window, cx| this.edit(input.clone(), window, cx));
            rows.push(form::button("room-edit", t("rooms.edit"), free, edit).into_any_element());
        }
        let (revision, roles) = (details.revision.clone(), owner && free && supports(&self.session, "room_roles"));
        let members = cx.listener(move |this, _, window, cx| {
            let account = (this.session.clone(), this.rid.clone());
            native_roster::open(&cx.entity(), account, revision.clone(), roles, window, cx);
        });
        rows.push(form::button("room-members", t("rooms.members"), true, members).into_any_element());
        if details.room.kind != RoomKind::Direct && supports(&self.session, "room_leave") {
            let revision = details.revision.clone();
            let leave = cx.listener(move |this, _, window, cx| this.leave(revision.clone(), window, cx));
            let button = form::button("room-leave", t("rooms.leave"), free && !self.busy, leave).danger();
            rows.push(button.into_any_element());
        }
        rows
    }
}

impl Render for Info {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = form::body("native-room-info");
        let Some(details) = self.details.clone() else {
            let key = if self.failed { "info.failed" } else { "crypto.loading" };
            return body.child(form::note(t(key)).text_center());
        };
        if self.failed {
            return body.child(form::note(t("info.failed")).text_center());
        }
        body.child(self.header(&details, window, cx))
            .children(self.translation.clone())
            .children(self.personal(&details, cx))
            .children(self.controls(&details, cx))
            .children(self.status.map(|key| form::note(t(key)).text_center()))
    }
}

/// PNG and JPEG, told by how the file starts: its name may lie.
fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else {
        None
    }
}

async fn set_picture(session: &NativeSession, rid: &str, path: std::path::PathBuf) -> bool {
    let set = async {
        let size = tokio::fs::metadata(&path).await.ok()?.len();
        if size == 0 || size > PICTURE_LIMIT {
            return None;
        }
        let bytes = tokio::fs::read(&path).await.ok()?;
        let upload = rv_core::native::store::AvatarUpload::from_bytes(picture_type(&bytes)?.to_owned(), &bytes);
        let details = session.room_details(rid).await.ok()?;
        let input = rv_core::native::profiles::AvatarCommand {
            operation_id: room_operation_id(),
            expected_revision: details.revision,
        };
        session.set_room_avatar(rid, input, upload).await.ok()
    };
    set.await.is_some()
}

/// The form's starting values. `voice` only where its switch shows: an owner,
/// a room that is not direct, a server announcing voice. None leaves the flag
/// as it is.
fn values(details: &RoomDetails, session: &NativeSession) -> UpdateRoom {
    let voice = details.permissions.role == RoomRole::Owner
        && details.room.kind != RoomKind::Direct
        && session.voice_announced();
    UpdateRoom {
        operation_id: String::new(),
        expected_revision: details.revision.clone(),
        name: details.room.name.clone(),
        private: details.room.kind == RoomKind::Private,
        topic: details.topic.clone(),
        description: details.description.clone(),
        announcement: details.announcement.clone(),
        read_only: details.read_only,
        voice: voice.then_some(details.voice),
    }
}

/// The settings of a room, as one form.
struct Edit {
    session: Arc<NativeSession>,
    rid: String,
    input: UpdateRoom,
    name: Entity<InputState>,
    topic: Entity<TextareaState>,
    description: Entity<TextareaState>,
    announcement: Entity<TextareaState>,
    busy: bool,
    status: Option<&'static str>,
    dialog: Option<DialogId>,
}

impl Edit {
    fn new(
        session: Arc<NativeSession>,
        rid: String,
        input: UpdateRoom,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = |text: &str, window: &mut Window, cx: &mut Context<Self>| {
            let text = text.to_owned();
            cx.new(|cx| {
                let mut field = TextareaState::new(window, cx).auto_grow(2, 6);
                field.set_value(text, window, cx);
                field
            })
        };
        let name = cx.new(|cx| InputState::new(window, cx).default_value(input.name.clone()));
        let topic = text(&input.topic, window, cx);
        let description = text(&input.description, window, cx);
        let announcement = text(&input.announcement, window, cx);
        let form = format!("room {rid}");
        kept::keep(&form, "name", &name, window, cx);
        kept::keep(&form, "topic", &topic, window, cx);
        kept::keep(&form, "description", &description, window, cx);
        kept::keep(&form, "announcement", &announcement, window, cx);
        Edit { name, topic, description, announcement, session, rid, input, busy: false, status: None, dialog: None }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = None;
        cx.notify();
        let read = |field: &Entity<TextareaState>| field.read(cx).value().to_string();
        let input = UpdateRoom {
            operation_id: room_operation_id(),
            name: self.name.read(cx).value().to_string(),
            topic: read(&self.topic),
            description: read(&self.description),
            announcement: read(&self.announcement),
            ..self.input.clone()
        };
        let (session, rid) = (self.session.clone(), self.rid.clone());
        cx.work_in(window, async move { session.update_room(&rid, input).await }, |this, saved, window, cx| {
            this.busy = false;
            cx.notify();
            match saved {
                Ok(()) => {
                    kept::forget(&format!("room {}", this.rid), cx);
                    if let Some(dialog) = this.dialog.take() {
                        window.close_dialog_by_id(dialog, cx);
                    }
                }
                Err(error) => this.status = Some(error_key(error.code())),
            }
        });
    }
}

impl Render for Edit {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = |key: &'static str, field: &Entity<TextareaState>| {
            div().child(form::section(t(key))).child(Textarea::new(field).aria_label(t(key)))
        };
        form::body("native-room-edit")
            .child(form::note(t("rooms.revision")))
            .child(widgets::pill_field(t("native.room_name"), &self.name, window, cx))
            .child(area("info.topic", &self.topic))
            .child(area("info.description", &self.description))
            .child(area("info.announcement", &self.announcement))
            .child(form::switch(
                "room-private",
                t("native.private"),
                "",
                self.input.private,
                cx.listener(|this, on: &bool, _, cx| {
                    this.input.private = *on;
                    cx.notify();
                }),
            ))
            .child(form::switch(
                "room-read-only",
                t("info.read_only"),
                "",
                self.input.read_only,
                cx.listener(|this, on: &bool, _, cx| {
                    this.input.read_only = *on;
                    cx.notify();
                }),
            ))
            .children(self.input.voice.map(|voice| {
                form::switch(
                    "room-voice",
                    t("voice_session.channel"),
                    t("voice_session.channel_hint"),
                    voice,
                    cx.listener(|this, on: &bool, _, cx| {
                        this.input.voice = Some(*on);
                        cx.notify();
                    }),
                )
            }))
            .children(self.status.map(|key| form::failure(t(key))))
            .child(form::button(
                "room-save",
                t("settings.save"),
                !self.busy,
                cx.listener(|this, _, window, cx| this.save(window, cx)),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_picture_is_told_by_its_content() {
        assert_eq!(picture_type(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(picture_type(b"\xff\xd8\xff\xe0"), Some("image/jpeg"));
        assert_eq!(picture_type(b"GIF89a"), None);
        assert_eq!(picture_type(b""), None);
    }

    #[test]
    fn a_refusal_names_its_reason() {
        assert_eq!(error_key("last_room_owner"), "rooms.last_owner");
        assert_eq!(error_key("something_else"), "rooms.failed");
    }
}
