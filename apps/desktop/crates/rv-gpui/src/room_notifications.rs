//! A room's own notifications (Rocket.Chat): Default, All messages, Mentions
//! or Nothing, desktop and push together. Shown from the stored
//! subscription, which the server's broadcasts keep current while it is open.

use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::actions::ROOM_NOTIFICATION_LEVELS;
use rv_core::session::Session;
use rv_desktop::i18n::t;
use tokio::sync::broadcast::error::RecvError;

use crate::panels;
use crate::style;
use crate::ui::Tasks;

pub struct RoomNotifications {
    session: Arc<Session>,
    rid: String,
    selected: usize,
    saving: bool,
    failed: bool,
    _changes: Task<()>,
}

/// Where the stored choice sits among the levels: a room another client
/// silenced shows Nothing, which is what it does.
fn level_at(own: Option<&str>, silenced: bool) -> usize {
    let level = if silenced { "nothing" } else { own.unwrap_or("default") };
    ROOM_NOTIFICATION_LEVELS.iter().position(|known| *known == level).unwrap_or(0)
}

/// The choice for the room `rid`, or nothing where the server has none.
pub fn group(session: &Arc<Session>, rid: &str, cx: &mut App) -> Option<Entity<RoomNotifications>> {
    if !session.room_notifications_available() {
        return None;
    }
    let (session, rid) = (session.clone(), rid.to_owned());
    Some(cx.new(|cx| {
        let (mut changes, watched) = (session.store.changes(), rid.clone());
        let follow = cx.spawn(async move |this: WeakEntity<RoomNotifications>, cx| {
            loop {
                match changes.recv().await {
                    Ok(change) if !change.rooms && !change.rids.contains(&watched) => continue,
                    Err(RecvError::Closed) => return,
                    _ => {}
                }
                let read = this.update(cx, |this, cx| {
                    if !this.saving {
                        this.read(cx);
                    }
                });
                if read.is_err() {
                    return;
                }
            }
        });
        let mut this = RoomNotifications { session, rid, selected: 0, saving: false, failed: false, _changes: follow };
        this.read(cx);
        this
    }))
}

impl RoomNotifications {
    fn read(&mut self, cx: &mut Context<Self>) {
        let (own, silenced) = self.session.store.room_notifications(&self.rid);
        self.selected = level_at(own.as_deref(), silenced);
        cx.notify();
    }

    fn save(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(level) = ROOM_NOTIFICATION_LEVELS.get(at).filter(|_| !self.saving && at != self.selected) else {
            return;
        };
        (self.selected, self.saving, self.failed) = (at, true, false);
        cx.notify();
        let (session, rid) = (self.session.clone(), self.rid.clone());
        cx.work(async move { session.room_notifications(&rid, level).await }, |this, saved, cx| {
            this.saving = false;
            if let Err(e) = saved {
                eprintln!("Room notifications not saved: {e}");
                this.failed = true;
                this.read(cx);
            }
            cx.notify();
        });
    }
}

impl Render for RoomNotifications {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let names =
            ROOM_NOTIFICATION_LEVELS.iter().map(|level| t(&format!("room_notifications.{level}")).into()).collect();
        let title = t("room_notifications.title");
        let choice =
            panels::choice("room-notifications", title, names, self.selected, !self.saving, move |at, _, cx| {
                let _ = this.update(cx, |this, cx| this.save(at, cx));
            });
        div()
            .w_full()
            .mt(px(12.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(panels::boxed().child(panels::setting(title, None, choice)))
            .when(self.failed, |column| {
                column.child(panels::sub(t("room_notifications.failed")).text_color(rgb(style::DANGER)))
            })
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_silenced_room_shows_nothing_and_an_unknown_level_the_default() {
        assert_eq!(ROOM_NOTIFICATION_LEVELS[level_at(Some("all"), true)], "nothing");
        assert_eq!(ROOM_NOTIFICATION_LEVELS[level_at(Some("mentions"), false)], "mentions");
        assert_eq!(ROOM_NOTIFICATION_LEVELS[level_at(None, false)], "default");
        assert_eq!(ROOM_NOTIFICATION_LEVELS[level_at(Some("from the future"), false)], "default");
    }
}
