//! A message's menu on Rocket.Chat, Mattermost, Slack and Teams: my usual
//! reactions, then what the server's rules let me do with it.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::*;
use rv_core::actions::{self, Action, ActionContext};
use rv_core::provider::Chat;
use rv_core::session::Session;
use rv_core::store::MessageRow;
use rv_desktop::i18n::t;
use rv_desktop::media::save_to_downloads;
use serde_json::Value;

use crate::admin::ReportTarget;
use crate::chat::ChatPage;
use crate::reactions::{self, Quick, React};
use crate::ui::{self, MenuItem, Tasks};
use crate::{reminders, translation};

/// The room a message is in, as its actions depend on it.
#[derive(Clone, Default)]
pub struct RoomContext {
    pub rid: String,
    pub name: String,
    pub read_only: bool,
    pub encrypted: bool,
    pub in_thread: bool,
}

/// The attachment a Download saves: the original file, not a thumbnail.
fn file_of(attachments: Option<&str>) -> Option<(String, String)> {
    let list: Vec<Value> = serde_json::from_str(attachments?).ok()?;
    list.iter().find_map(|a| {
        let link = a.get("title_link").or_else(|| a.get("image_url")).and_then(Value::as_str)?;
        let name = a.get("title").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("file");
        Some((link.to_owned(), name.to_owned()))
    })
}

/// What the server's rules let me do with the message.
pub async fn allowed(session: &Arc<Session>, row: &MessageRow, room: &RoomContext) -> Vec<Action> {
    let settings = session.settings().await.clone();
    let permissions = session.permissions(&room.rid).await;
    actions::possible_actions(&ActionContext {
        author_id: &row.author_id,
        ts: row.ts,
        system_type: row.system_type.as_deref(),
        text: row.text.as_deref(),
        has_file: file_of(row.attachments.as_deref()).is_some(),
        me: &session.info.user_id,
        settings: &settings,
        permissions: permissions.as_deref(),
        read_only: room.read_only,
        encrypted: room.encrypted,
        in_thread: room.in_thread,
        pinned: row.pinned,
        starred: row.starred_by(&session.info.user_id),
        now: chrono::Utc::now().timestamp_millis(),
        outbox: row.outbox_status.as_deref(),
        provider: session.provider_actions(&room.rid),
    })
}

pub fn open(
    page: &mut ChatPage,
    row: MessageRow,
    at: Point<Pixels>,
    room: RoomContext,
    window: &mut Window,
    cx: &mut Context<ChatPage>,
) {
    let Some(session) = page.session() else { return };
    let (asked, context) = ((session.clone(), row.clone()), room.clone());
    cx.work_in(window, async move { allowed(&asked.0, &asked.1, &context).await }, move |page, allowed, window, cx| {
        if allowed.is_empty() || !page.shows_session(&session) || page.current_rid().as_deref() != Some(&room.rid) {
            return;
        }
        let menu = Menu { page: cx.weak_entity(), session, row: Rc::new(row), room };
        let quick = allowed.contains(&Action::React).then(|| menu.quick());
        let items = menu.items(&allowed, at, cx);
        let draw = move |window: &mut Window, cx: &mut App| {
            div()
                .flex()
                .flex_col()
                .children(quick.as_ref().map(|quick| quick.row(window, cx)))
                .child(ui::menu_rows(&items))
                .into_any_element()
        };
        ui::popup(at, Anchor::TopLeft, draw, window, cx);
    });
}

struct Menu {
    page: WeakEntity<ChatPage>,
    session: Arc<Session>,
    row: Rc<MessageRow>,
    room: RoomContext,
}

impl Menu {
    fn act(
        &self,
        icon: IconName,
        label: &str,
        run: impl Fn(&mut ChatPage, &MessageRow, &mut Window, &mut Context<ChatPage>) + 'static,
    ) -> MenuItem {
        let (page, row) = (self.page.clone(), self.row.clone());
        MenuItem::new(icon, label.to_owned(), move |window, cx| {
            let _ = page.update(cx, |page, cx| run(page, &row, window, cx));
        })
    }

    fn quick(&self) -> Quick {
        let session = &self.session;
        let mine: Vec<String> = actions::reactions(self.row.reactions.as_deref(), &session.info.username)
            .into_iter()
            .filter(|reaction| reaction.mine)
            .map(|reaction| reaction.shortcode)
            .collect();
        let (page, id, asked) = (self.page.clone(), self.row.id.clone(), session.clone());
        let react: React = Rc::new(move |code, add, _, cx| {
            if add {
                reactions::record(&asked.info.base_url, &asked.info.user_id, code);
            }
            // Rocket.Chat takes a standard emoji by one of its own names only.
            let named = if add { rv_core::emoji::rc_reaction(code).unwrap_or(code) } else { code };
            let (session, id, shortcode) = (asked.clone(), id.clone(), format!(":{named}:"));
            let _ = page.update(cx, |_, cx| {
                cx.work(async move { session.react(&id, &shortcode, add).await }, |page, done, cx| {
                    if done.is_err() {
                        page.toast(t("actions.refused"), cx);
                    }
                });
            });
        });
        Quick::new(Chat::Legacy(session.clone()), &mine, &session.custom_emoji_names(), react)
    }

    fn items(&self, allowed: &[Action], at: Point<Pixels>, cx: &mut Context<ChatPage>) -> Vec<MenuItem> {
        let (session, row, in_thread) = (&self.session, &self.row, self.room.in_thread);
        let unsent = row.outbox_status.is_some();
        let mut items = Vec::new();
        for action in allowed {
            let item = match action {
                Action::React => continue,
                Action::Reply => {
                    items.push(self.act(IconName::Reply, t("actions.reply"), move |page, row, window, cx| {
                        page.start_reply(row, in_thread, window, cx);
                    }));
                    if !session.forwarding_available()
                        || !actions::forwardable(allowed, row.system_type.as_deref(), unsent)
                    {
                        continue;
                    }
                    items.push(self.act(IconName::Forward, t("actions.forward"), |page, row, window, cx| {
                        page.forward_message(row, window, cx);
                    }));
                    if !session.discussions_available() {
                        continue;
                    }
                    self.act(IconName::MessagesSquare, t("discussion.start"), |page, row, window, cx| {
                        page.start_discussion(Some(row), window, cx);
                    })
                }
                Action::ReplyInThread => {
                    self.act(IconName::MessageSquare, t("actions.reply_thread"), |page, row, window, cx| {
                        page.user_navigation(cx);
                        page.open_thread(&row.id, window, cx);
                    })
                }
                Action::Copy => {
                    let words = row.text.as_deref().and_then(|text| session.copy_text(text));
                    self.act(IconName::Copy, t("actions.copy"), move |page, _, _, cx| {
                        if let Some(words) = &words {
                            cx.write_to_clipboard(ClipboardItem::new_string(words.to_string()));
                            page.toast(t("actions.copied"), cx);
                        }
                    })
                }
                Action::Download => {
                    let session = session.clone();
                    self.act(IconName::Download, t("actions.download"), move |_, row, _, cx| {
                        let Some((link, name)) = file_of(row.attachments.as_deref()) else { return };
                        cx.work(save_to_downloads(session.clone(), link, name), |page, saved, cx| {
                            let words = if saved.is_some() { "actions.saved" } else { "actions.save_failed" };
                            page.toast(t(words), cx);
                        });
                    })
                }
                Action::Edit => self.act(IconName::Pencil, t("actions.edit"), move |page, row, window, cx| {
                    page.start_edit(row, in_thread, window, cx);
                }),
                Action::Delete => self.delete(unsent),
                Action::Pin => self.mark(IconName::Pin, *action, "actions.pin", "actions.pinned"),
                Action::Unpin => self.mark(IconName::PinOff, *action, "actions.unpin", "actions.unpinned"),
                Action::Star => self.mark(IconName::Star, *action, "actions.star", "actions.starred"),
                Action::Unstar => self.mark(IconName::StarOff, *action, "actions.unstar", "actions.unstarred"),
            };
            items.push(item);
        }
        if !self.room.encrypted {
            items.extend(translation::menu(&session.info, row, cx));
        }
        if reminders::offered(row) {
            let page = self.page.clone();
            let say = Rc::new(move |words: String, cx: &mut App| {
                let _ = page.update(cx, |page, cx| page.toast(words, cx));
            });
            items.push(reminders::menu_item(at, &session.info, reminders::Draft::of(row, &self.room.name), say));
        }
        // Anyone may report someone else's message; not a system line.
        if row.author_id != session.info.user_id && row.system_type.is_none() && !unsent {
            let report = self.act(IconName::Flag, t("report.action"), |page, row, window, cx| {
                page.report(ReportTarget::Message(row.id.clone()), window, cx);
            });
            items.push(report.danger());
        }
        items
    }

    fn delete(&self, unsent: bool) -> MenuItem {
        let (page, session) = (self.page.clone(), self.session.clone());
        let (rid, id) = (self.room.rid.clone(), self.row.id.clone());
        let delete = move |_: &mut Window, cx: &mut App| {
            let (session, rid, id) = (session.clone(), rid.clone(), id.clone());
            let _ = page.update(cx, |_, cx| {
                cx.work(async move { session.delete(&rid, &id).await }, |page, done, cx| {
                    if done.is_err() {
                        page.toast(t("actions.refused"), cx);
                    }
                });
            });
        };
        MenuItem::new(IconName::Trash, t("actions.delete"), move |window, cx| {
            if unsent {
                return delete(window, cx);
            }
            let (title, body) = (t("actions.delete_title"), t("actions.delete_body"));
            ui::confirm(title, body, t("actions.delete"), true, delete.clone(), window, cx);
        })
        .danger()
    }

    fn mark(&self, icon: IconName, action: Action, label: &'static str, done: &'static str) -> MenuItem {
        let session = self.session.clone();
        self.act(icon, t(label), move |_, row, _, cx| {
            let (session, id) = (session.clone(), row.id.clone());
            let work = async move {
                match action {
                    Action::Pin => session.pin(&id).await,
                    Action::Unpin => session.unpin(&id).await,
                    Action::Star => session.star(&id, true).await,
                    _ => session.star(&id, false).await,
                }
            };
            cx.work(work, move |page, marked, cx| {
                page.toast(t(if marked.is_ok() { done } else { "actions.refused" }), cx);
            });
        })
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_download_saves_the_original_under_its_own_name() {
        let picture = r#"[{"text":"a quote"},{"title":"cat.png","title_link":"/file/cat","image_url":"/thumb/cat"}]"#;
        assert_eq!(file_of(Some(picture)), Some(("/file/cat".into(), "cat.png".into())));
        assert_eq!(file_of(Some(r#"[{"image_url":"/x","title":""}]"#)), Some(("/x".into(), "file".into())));
        assert_eq!(file_of(Some(r#"[{"text":"a quote"}]"#)), None);
        assert_eq!(file_of(Some("not json")), None);
        assert_eq!(file_of(None), None);
    }
}
