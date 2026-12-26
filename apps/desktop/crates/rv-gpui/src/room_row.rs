//! One conversation in the room list.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::live::Presence;
use rv_core::media::room_photo;
use rv_core::provider::Chat;
use rv_core::store::RoomRow;
use rv_desktop::i18n::{self, t};

use crate::assets::icon;
use crate::media::{self, Provider};
use crate::rows::short_time;
use crate::style::{self, fs, readable};
use crate::ui::tip;
use crate::widgets::{self, Glyph, TileSize};

/// What a room's row says, read once per version of the room.
pub struct Line {
    name: SharedString,
    preview: SharedString,
    /// The last message is there and cannot be read.
    locked: bool,
}

impl Line {
    pub fn of(room: &RoomRow, chat: &Chat) -> Rc<Self> {
        let session = chat.legacy();
        let status = room.dm_other_uid.as_deref().and_then(|uid| session?.status_emoji(uid));
        let name = status.map_or_else(|| room.name.clone(), |emoji| format!("{} {emoji}", room.name));
        let (preview, locked) = preview(room, chat);
        Rc::new(Line { name: name.into(), preview: preview.into(), locked })
    }
}

fn preview(room: &RoomRow, chat: &Chat) -> (String, bool) {
    let system = room.last_type.as_deref().filter(|kind| *kind != "e2e");
    let last = room.last_message.as_deref();
    let clear = room.last_encrypted.as_deref().zip(chat.legacy()).and_then(|(raw, s)| s.decrypt(&room.rid, raw));
    if let Some(text) = &clear {
        return (rv_core::runs::preview(text), false);
    }
    if let Some(kind) = system {
        // A Vibez call is a voice ring, not Rocket.Chat's video meeting.
        if chat.native().is_some() && kind == "videoconf" {
            return (t("voice_session.call").to_owned(), false);
        }
        // Its outcome, standing alone: "📞 Missed call", "📞 Call · 12 min".
        if let Some(summary) = i18n::call_summary(kind, last.unwrap_or_default()) {
            return (summary, false);
        }
        let author = room.last_author.as_deref().unwrap_or_default();
        let line = format!("{author} {}", i18n::system_message(kind, last.unwrap_or_default()));
        return (line.trim().to_owned(), false);
    }
    match (last, room.encrypted) {
        // A quote previews by its own words; a forward (no words) says it is one.
        (Some(text), _) => match rv_core::actions::preview_words(text) {
            Some(words) => (rv_core::runs::preview(words), false),
            None => (t("rooms.quoted_message").to_owned(), false),
        },
        (None, true) => (t("rooms.encrypted").to_owned(), true),
        (None, false) => (String::new(), false),
    }
}

/// A room's square: its initial, "#", or a lock.
pub fn tile(
    name: &str,
    kind: &str,
    encrypted: bool,
    size: TileSize,
    photo: Option<std::sync::Arc<RenderImage>>,
) -> Div {
    let glyph: Glyph = if encrypted || kind == "p" {
        Glyph::Icon(IconName::Lock)
    } else if kind == "d" {
        widgets::initial(name).into()
    } else {
        "#".into()
    };
    widgets::tile(name, glyph, size, encrypted, photo)
}

/// The room's own photo, once it is loaded.
pub fn photo(room: &RoomRow, chat: &Chat, window: &Window, cx: &mut App) -> Option<std::sync::Arc<RenderImage>> {
    match chat {
        Chat::Legacy(session) => {
            media::image(&Provider::RocketChat(session.clone()), &room_photo(room, session.e2e_unlocked())?, window, cx)
        }
        Chat::Native(_) => widgets::native_photo(chat, room.avatar_etag.as_deref()?, window, cx),
        Chat::WhatsApp(session) => media::of_bytes(&session.photo(&room.rid)?, cx),
    }
}

pub fn locked(room: &RoomRow, chat: &Chat) -> bool {
    room.encrypted && !chat.legacy().is_some_and(|s| s.e2e_unlocked())
}

pub fn presence(room: &RoomRow, chat: &Chat) -> Option<Presence> {
    match chat {
        Chat::Legacy(session) => session.presence(room.dm_other_uid.as_deref()?),
        Chat::Native(session) => session.room_presence(&room.rid),
        Chat::WhatsApp(_) => None,
    }
}

pub fn row(room: &RoomRow, line: &Line, chat: &Chat, selected: bool, window: &Window, cx: &mut App) -> Div {
    let unread = room.unread > 0 || room.alert;
    let tile = tile(&room.name, &room.kind, locked(room, chat), TileSize::Room, photo(room, chat, window, cx));
    let ground = if selected { style::RAISED } else { style::SIDEBAR };
    let name = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(fs(15.))
        .line_height(fs(21.))
        .font_weight(if unread { style::BLACK } else { style::BOLD })
        .text_color(rgb(if unread { style::TITLE } else { style::NAME }))
        .child(readable(line.name.clone()));
    let time = div()
        .flex_none()
        .text_size(fs(11.5))
        .font_weight(if unread { style::BOLD } else { style::SEMIBOLD })
        .text_color(rgb(if unread { style::YELLOW } else { style::FAINT }))
        .child(readable(short_time(room.last_ts)));
    let preview = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(fs(12.5))
        .line_height(fs(18.))
        .text_color(rgb(if unread { style::NAME } else { style::MUTED }))
        .when(line.locked, |preview| preview.italic())
        .child(readable(line.preview.clone()));
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(10.))
        .py(px(9.))
        .child(widgets::with_presence(tile, presence(room, chat), ground))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .when(room.voice, |top| {
                            top.child(
                                div()
                                    .id("voice-channel")
                                    .tooltip(tip(t("voice_session.channel")))
                                    .child(icon(IconName::Volume2).size(px(14.)).text_color(rgb(style::CYAN))),
                            )
                        })
                        .child(name)
                        .child(time),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .min_h(px(18.))
                        .child(preview)
                        .when(room.unread > 0, |line| {
                            line.child(widgets::unread_badge(room.unread, room.mentions).min_w(px(36.)))
                        }),
                ),
        )
}
