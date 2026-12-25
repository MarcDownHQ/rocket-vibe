//! A room's picture, picked from the disk; it changes at once.

use gpui_kit::component::Disableable;
use gpui_kit::component::button::Button;
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_desktop::i18n::t;
use rv_desktop::on_tokio;
use std::path::{Path, PathBuf};

use crate::panels;

const NATIVE_LIMIT: u64 = 2 * 1024 * 1024;

pub struct RoomAvatar {
    chat: Chat,
    rid: String,
    busy: bool,
    status: Option<&'static str>,
}

pub fn controls(chat: Chat, rid: &str, cx: &mut App) -> Entity<RoomAvatar> {
    let rid = rid.to_owned();
    cx.new(|_| RoomAvatar { chat, rid, busy: false, status: None })
}

/// The kinds of picture every server takes for a room.
fn picture_mime(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        _ => None,
    }
}

async fn save(chat: Chat, rid: String, path: PathBuf) -> Result<(), String> {
    let mime = picture_mime(&path).ok_or("not a picture")?;
    match chat {
        Chat::Legacy(session) => {
            session.set_room_avatar(&rid, &path, mime).await.map(|_| ()).map_err(|e| e.to_string())
        }
        Chat::WhatsApp(_) => Err("unsupported".into()),
        Chat::Native(session) => {
            let size = tokio::fs::metadata(&path).await.map_err(|e| e.to_string())?.len();
            if size == 0 || size > NATIVE_LIMIT {
                return Err("avatar_too_large".into());
            }
            let bytes = tokio::fs::read(path).await.map_err(|e| e.to_string())?;
            let details = session.room_details(&rid).await.map_err(|e| e.code().to_owned())?;
            let input = rv_core::native::profiles::AvatarCommand {
                operation_id: rv_core::native::room_operation_id(),
                expected_revision: details.revision,
            };
            let picture = rv_core::native::store::AvatarUpload::from_bytes(mime.to_owned(), &bytes);
            session.set_room_avatar(&rid, input, picture).await.map(|_| ()).map_err(|e| e.code().to_owned())
        }
    }
}

impl RoomAvatar {
    fn change(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.status = None;
        cx.notify();
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("room_avatar.change").into()),
        });
        let (chat, rid) = (self.chat.clone(), self.rid.clone());
        cx.spawn(async move |this, cx| {
            let path = picked.await.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next());
            let status = match path {
                None => None,
                Some(path) => Some(match on_tokio(save(chat, rid, path)).await {
                    Ok(()) => "settings.saved",
                    Err(error) => {
                        eprintln!("Channel image refused: {error}");
                        "room_avatar.failed"
                    }
                }),
            };
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.status = status;
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for RoomAvatar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(
                Button::new("room-avatar-change")
                    .w_full()
                    .label(t("room_avatar.change"))
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, _, cx| this.change(cx))),
            )
            .children(self.status.map(|key| panels::centered(t(key))))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn only_png_and_jpeg_are_sent() {
        assert_eq!(picture_mime(Path::new("/a/B.PNG")), Some("image/png"));
        assert_eq!(picture_mime(Path::new("b.jpeg")), Some("image/jpeg"));
        assert_eq!(picture_mime(Path::new("c.svg")), None);
        assert_eq!(picture_mime(Path::new("png")), None);
    }
}
