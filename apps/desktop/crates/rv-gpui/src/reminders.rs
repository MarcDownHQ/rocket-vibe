//! "Remind me" on a message, the list of the ones waiting, and the timer that
//! fires those due as notifications. They live on the device, in
//! `rv_core::reminders`.

use std::rc::Rc;

use chrono::{DateTime, Local, Utc};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{Sizable, WindowExt};
use gpui_kit::*;
use rv_core::reminders::{self, Owner, Reminder, Reminders};
use rv_core::session::SessionInfo;
use rv_core::store::MessageRow;
use rv_desktop::i18n::t;

use crate::notifier::Notifier;
use crate::scheduled::{self, PickWords};
use crate::style::{self, fs, readable};
use crate::ui::{self, MenuItem, Pressable};

pub(crate) fn store() -> Reminders {
    Reminders::new(&rv_desktop::config_dir())
}

/// Where fired reminders go and the timer's next look. Touched at every
/// change, which the open list follows.
struct Driver {
    notifier: Rc<Notifier>,
    timer: Task<()>,
}

impl Global for Driver {}

/// Starts firing reminders through `notifier`: the missed ones at once, then
/// each at its time.
pub fn start(notifier: Rc<Notifier>, cx: &mut App) {
    cx.set_global(Driver { notifier, timer: Task::ready(()) });
    check(cx);
}

/// Fires what is due and waits for the next; again whenever one is set or cancelled.
pub(crate) fn check(cx: &mut App) {
    let Some(notifier) = cx.try_global::<Driver>().map(|driver| driver.notifier.clone()) else { return };
    let store = store();
    for reminder in store.take_due(Utc::now().timestamp()) {
        notifier.remind(&reminder, cx);
    }
    let wait = store.wait(Utc::now().timestamp());
    let timer = cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        cx.update(check);
    });
    cx.global_mut::<Driver>().timer = timer;
}

/// Signing out: the account's reminders go with it.
pub fn forget(info: &SessionInfo, cx: &mut App) {
    store().remove_account(info);
    check(cx);
}

/// What a reminder about a message keeps of it.
#[derive(Clone)]
pub struct Draft {
    rid: String,
    room_name: String,
    message_id: String,
    thread_id: Option<String>,
    author: String,
    text: Option<String>,
    has_attachment: bool,
}

impl Draft {
    pub fn of(row: &MessageRow, room_name: &str) -> Self {
        Draft {
            rid: row.rid.clone(),
            room_name: room_name.to_owned(),
            message_id: row.id.clone(),
            thread_id: row.thread_id.clone(),
            author: row.author.clone().filter(|a| !a.is_empty()).unwrap_or_else(|| row.author_id.clone()),
            text: row.text.clone(),
            has_attachment: row.attachments.as_deref().is_some_and(|a| a.trim_start().starts_with('[') && a.len() > 2),
        }
    }

    fn reminder(&self, due: i64) -> Reminder {
        Reminder::about(
            &self.rid,
            &self.room_name,
            &self.message_id,
            self.thread_id.as_deref(),
            &self.author,
            self.text.as_deref(),
            self.has_attachment,
            due,
            Utc::now().timestamp(),
        )
    }
}

/// Whether a message can carry a reminder: a sent one, not a system line.
pub fn offered(row: &MessageRow) -> bool {
    row.outbox_status.is_none() && row.system_type.is_none() && !row.id.is_empty()
}

pub type Say = Rc<dyn Fn(String, &mut App)>;

/// The message menu's entry: "Remind me", which opens its choices in the
/// menu's place, or "Cancel reminder (<when>)" while one is pending.
pub fn menu_item(at: Point<Pixels>, info: &SessionInfo, draft: Draft, say: Say) -> MenuItem {
    let info = info.clone();
    match store().get(&info, &draft.message_id) {
        Some(pending) => MenuItem::new(IconName::BellOff, reminders::cancel_label(&pending), move |_, cx| {
            let cancelled = store().cancel(&info, &draft.message_id);
            say(t(if cancelled.is_ok() { "reminders.cancelled" } else { "reminders.not_saved" }).to_owned(), cx);
            check(cx);
        }),
        None => MenuItem::new(IconName::BellPlus, t("reminders.remind_me"), move |window, cx| {
            choices(at, info.clone(), draft.clone(), say.clone(), window, cx);
        }),
    }
}

fn choices(at: Point<Pixels>, info: SessionInfo, draft: Draft, say: Say, window: &mut Window, cx: &mut App) {
    let set: scheduled::Chosen = Rc::new(move |due: DateTime<Utc>, _, cx| {
        let due = due.timestamp();
        let kept = store().set(&info, draft.reminder(due));
        say(kept.map_or_else(|_| t("reminders.not_saved").to_owned(), |()| reminders::notice(due)), cx);
        check(cx);
    });
    let (hour, three, tomorrow, pick) = (set.clone(), set.clone(), set.clone(), set);
    let items = vec![
        MenuItem::heading(t("reminders.remind_me")),
        MenuItem::plain(t("reminders.in_hour"), move |window, cx| {
            hour(reminders::in_hours(Utc::now(), 1), window, cx);
        }),
        MenuItem::plain(t("reminders.in_three_hours"), move |window, cx| {
            three(reminders::in_hours(Utc::now(), 3), window, cx);
        }),
        MenuItem::plain(t("reminders.tomorrow"), move |window, cx| {
            tomorrow(reminders::tomorrow_at_nine(&Local::now()).with_timezone(&Utc), window, cx);
        }),
        MenuItem::plain(t("reminders.pick"), move |window, cx| {
            let words = PickWords {
                heading: t("reminders.pick"),
                hint: t("reminders.pick_hint"),
                cancel: t("reminders.cancel"),
                confirm: t("reminders.remind_me"),
            };
            scheduled::pick_time(words, reminders::accepted, pick.clone(), window, cx);
        }),
    ];
    ui::menu(at, items, window, cx);
}

/// The account's pending reminders, soonest first: a row opens its message the
/// way its notification would.
struct List {
    info: SessionInfo,
    pending: Vec<Reminder>,
}

pub fn list(info: &SessionInfo, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        cx.observe_global::<Driver>(|this: &mut List, cx| {
            this.pending = store().pending(&this.info);
            cx.notify();
        })
        .detach();
        List { info: info.clone(), pending: store().pending(info) }
    });
    ui::dialog(t("reminders.title"), 440., view, window, cx);
}

impl Render for List {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> = self
            .pending
            .iter()
            .enumerate()
            .map(|(at, reminder)| {
                let about = format!("{} · {}", reminder.room_name, reminder.author);
                let (opened, info, id) = (reminder.clone(), self.info.clone(), reminder.message_id.clone());
                let name = format!("{about}, {}, {}", reminder.when(), reminder.excerpt);
                scheduled::line(at, reminder.when().into(), Some(about.into()), reminder.excerpt.clone().into())
                    .pressable(Role::Button)
                    .aria_label(name)
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(style::BORDER)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.close_dialog(cx);
                        if let Some(link) = reminders::link(&Owner::of(&this.info), &opened) {
                            crate::window::with(cx, move |app, window, cx| app.open_link(&link, window, cx));
                        }
                    }))
                    .child(Button::new(("reminder-cancel", at)).ghost().small().label(t("reminders.cancel")).on_click(
                        move |_, _, cx| {
                            cx.stop_propagation();
                            let _ = store().cancel(&info, &id);
                            check(cx);
                        },
                    ))
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty().then(|| {
            div()
                .py(px(24.))
                .text_center()
                .text_size(fs(14.))
                .text_color(rgb(style::MUTED))
                .child(readable(t("reminders.empty")))
        });
        div()
            .min_h_0()
            .max_h(px(460.))
            .overflow_y_scrollbar()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(empty)
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn row() -> MessageRow {
        MessageRow {
            id: "m1".into(),
            rid: "r1".into(),
            author_id: "u1".into(),
            text: Some("lunch?".into()),
            ..Default::default()
        }
    }

    #[test]
    fn only_a_sent_message_can_be_reminded_of() {
        assert!(offered(&row()));
        assert!(!offered(&MessageRow { outbox_status: Some("pending".into()), ..row() }));
        assert!(!offered(&MessageRow { system_type: Some("uj".into()), ..row() }));
        assert!(!offered(&MessageRow { id: String::new(), ..row() }));
    }

    #[test]
    fn a_draft_names_the_author_and_knows_of_a_file() {
        let draft = Draft::of(&row(), "Lunch");
        assert_eq!((draft.author.as_str(), draft.has_attachment), ("u1", false));
        let draft = Draft::of(
            &MessageRow { author: Some("Bob".into()), attachments: Some(r#"[{"title":"a"}]"#.into()), ..row() },
            "Lunch",
        );
        assert_eq!((draft.author.as_str(), draft.has_attachment), ("Bob", true));
        assert!(!Draft::of(&MessageRow { attachments: Some("[]".into()), ..row() }, "Lunch").has_attachment);
        let reminder = draft.reminder(4_000_000_000);
        assert_eq!((reminder.rid.as_str(), reminder.room_name.as_str()), ("r1", "Lunch"));
    }
}
