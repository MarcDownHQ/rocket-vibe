//! Server administration, for an administrator: a dialog like the settings
//! with the Dashboard, the Moderation of members' reports, the Rooms, the
//! Users, the Invitations and the Custom emoji (rv-core's `admin`, both
//! providers). Also the Report dialog every member uses on a message or an
//! account.

mod dashboard;
mod listing;
mod moderation;
mod people;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Enter, Input, InputState};
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::*;
use rv_core::admin::{self as core_admin, Admin, AdminError, Presence};
use rv_core::provider::Chat;
use rv_desktop::i18n::{self, t, tf};
use rv_desktop::on_tokio;

use crate::form::{Group, Host, PageId, Row, Run, Sidebar};
use crate::style::{self, fs};
use crate::ui::{confirm, toast};
use crate::widgets::{self, TileSize};

const MODERATION: &str = "moderation";

/// The administration being shown: the provider, and its dialog.
#[derive(Clone)]
struct Screen {
    admin: Admin,
    host: Host,
}

/// Opens the administration on its Dashboard. The caller checked `is_admin`.
pub fn open(admin: Admin, window: &mut Window, cx: &mut App) {
    let mut dialog = Sidebar::new(t("admin.title"));
    let mut add = |id: &'static str, icon, build: fn(Screen, &mut Window, &mut App) -> AnyView| {
        let admin = admin.clone();
        dialog.add(id, icon, t(&format!("admin.cat.{id}")), move |host, window, cx| {
            build(Screen { admin, host: host.clone() }, window, cx)
        });
    };
    add("dashboard", IconName::Server, dashboard::page);
    add(MODERATION, IconName::TriangleAlert, moderation::page);
    add("rooms", IconName::MessagesSquare, people::rooms);
    add("users", IconName::Users, people::users);
    if admin.invitations_supported() {
        add("invitations", IconName::UserPlus, |screen, window, cx| {
            crate::admin_invitations::page(screen.admin, &screen.host, window, cx)
        });
    }
    if admin.emoji_supported() {
        add("emoji", IconName::FaceSlightlySmiling, |screen, window, cx| {
            crate::admin_emoji::page(screen.admin, &screen.host, window, cx)
        });
    }
    dialog.present(None, window, cx);
}

pub fn error_text(error: &AdminError) -> &'static str {
    t(core_admin::error_key(&error.code))
}

fn local(text: &str, format: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(text).map_or_else(
        |_| text.to_owned(),
        |d| d.with_timezone(&chrono::Local).format_localized(format, i18n::locale()).to_string().trim().to_owned(),
    )
}

/// `2026-10-07T09:00:00Z` as a local date.
fn date(text: &str) -> String {
    local(text, "%e %b %Y")
}

/// `2026-10-07T09:00:00Z` as a local date and time.
pub fn date_time(text: &str) -> String {
    local(text, "%e %b %Y %H:%M")
}

fn count(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn presence(presence: Presence) -> rv_core::live::Presence {
    use rv_core::live::Presence as Shown;
    match presence {
        Presence::Online => Shown::Online,
        Presence::Away => Shown::Away,
        Presence::Busy => Shown::Busy,
        Presence::Offline => Shown::Offline,
    }
}

fn presence_text(presence: Presence) -> &'static str {
    t(&format!("presence.{}", presence.key()))
}

pub fn chat_of(admin: &Admin) -> Chat {
    match admin {
        Admin::RocketChat(session) => Chat::Legacy(session.clone()),
        Admin::Native(session) => Chat::Native(session.clone()),
    }
}

/// A person's tile with their photo when the server has one: with no version
/// it has none, and Rocket.Chat would answer a placeholder.
fn avatar(
    screen: &Screen,
    username: &str,
    version: Option<&str>,
    size: TileSize,
    window: &Window,
    cx: &mut App,
) -> Div {
    let photo = version
        .filter(|_| !username.is_empty())
        .and_then(|version| widgets::person_photo(&chat_of(&screen.admin), username, Some(version), window, cx));
    widgets::tile(username, widgets::initial(username), size, false, photo)
}

type Answer = Result<(), AdminError>;
type Done = Rc<dyn Fn(Answer, &mut Window, &mut App)>;
/// An action, told whether to give up the rooms the account owns alone.
type Work = Rc<dyn Fn(bool) -> Pin<Box<dyn Future<Output = Answer> + Send>>>;

/// Runs `work` without relinquishing; when Rocket.Chat answers that the
/// account owns rooms alone, names them in a second confirmation and runs it
/// again relinquishing them.
fn relinquishing(host: &Host, work: Work, done: Done, window: &Window, cx: &App) {
    let (h, again) = (host.clone(), work.clone());
    let first = move |answer: Answer, window: &mut Window, cx: &mut App| {
        let rooms = match &answer {
            Err(error) if error.code == "user-last-owner" => error.last_owner.clone(),
            _ => None,
        };
        let Some(rooms) = rooms else { return done(answer, window, cx) };
        let body: Vec<String> =
            [("admin.last_owner_removed", rooms.removed), ("admin.last_owner_transferred", rooms.transferred)]
                .into_iter()
                .filter(|(_, rooms)| !rooms.is_empty())
                .map(|(key, rooms)| tf(key, &[("rooms", &rooms.join(", "))]))
                .collect();
        confirm(
            t("admin.last_owner_title"),
            body.join("\n\n"),
            t("admin.last_owner_confirm"),
            true,
            move |window, cx| {
                let done = done.clone();
                h.work(again(true), move |answer, window, cx| done(answer, window, cx), window, cx);
            },
            window,
            cx,
        );
    };
    host.work(work(false), first, window, cx);
}

/// What an action on a subpage ends with: a toast, back from that page and the
/// lists read again, or why it failed.
fn finish(host: &Host, page: PageId, reload: impl Fn(&mut App) + 'static) -> Done {
    let host = host.clone();
    Rc::new(move |answer, window, cx| match answer {
        Ok(()) => {
            toast(t("admin.done"), window, cx);
            host.pop_if(page, cx);
            reload(cx);
        }
        Err(error) => toast(error_text(&error), window, cx),
    })
}

/// Photo, name, @username, presence and dates of an account.
fn person_group(screen: &Screen, user: &core_admin::AdminUser, window: &Window, cx: &mut App) -> Group {
    let name = shown_name(user);
    Group::new()
        .child(Row::new("person", name).subtitle(format!("@{}", user.username)).prefix(avatar(
            screen,
            &user.username,
            user.avatar.as_deref(),
            TileSize::Room,
            window,
            cx,
        )))
        .child(
            Row::new("presence", t("settings.presence"))
                .prefix(widgets::presence_dot(presence(user.status)))
                .value(presence_text(user.status)),
        )
        .children(user.created_at.as_ref().map(|at| Row::new("created", t("admin.created_label")).value(date(at))))
        .children(user.last_seen_at.as_ref().map(|at| Row::new("seen", t("admin.last_seen_label")).value(date(at))))
}

fn shown_name(user: &core_admin::AdminUser) -> String {
    if user.name.is_empty() { user.username.clone() } else { user.name.clone() }
}

/// What a member reports.
pub enum ReportTarget {
    Message(String),
    User(String),
}

/// The reasons typed and not sent, by what they report.
#[derive(Default)]
struct Reasons(HashMap<String, SharedString>);

impl Global for Reasons {}

/// Asks the reason (required, at most 1,000 characters), sends the report,
/// and says how it went.
pub fn report(admin: Admin, target: ReportTarget, window: &mut Window, cx: &mut App) {
    let (title, body, key) = match &target {
        ReportTarget::Message(id) => ("report.title_message", "report.body_message", format!("message:{id}")),
        ReportTarget::User(id) => ("report.user", "report.body_user", format!("user:{id}")),
    };
    let typed = cx.default_global::<Reasons>().0.get(&key).cloned().unwrap_or_default();
    let reason = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(t("report.reason"))
            .validate(|text, _| text.chars().count() <= core_admin::REASON_MAX)
            .default_value(typed)
    });
    let draft = key.clone();
    cx.observe(&reason, move |reason, cx| {
        let text = reason.read(cx).value();
        cx.default_global::<Reasons>().0.insert(draft.clone(), text);
    })
    .detach();
    let target = Rc::new(target);
    let focus = reason.clone();
    let send: Run = {
        let reason = reason.clone();
        Rc::new(move |window, cx| {
            let Some(text) = core_admin::valid_reason(&reason.read(cx).value()) else { return };
            window.close_dialog(cx);
            let (admin, id, message) = match &*target {
                ReportTarget::Message(id) => (admin.clone(), id.clone(), true),
                ReportTarget::User(id) => (admin.clone(), id.clone(), false),
            };
            let key = key.clone();
            window
                .spawn(cx, async move |cx| {
                    let sent = on_tokio(async move {
                        if message {
                            admin.report_message(&id, &text).await
                        } else {
                            admin.report_user(&id, &text).await
                        }
                    })
                    .await;
                    let _ = cx.update(|window, cx| toast(t(sent_key(&sent)), window, cx));
                    if sent.is_ok() {
                        let _ = cx.update(|_, cx| cx.default_global::<Reasons>().0.remove(&key));
                    }
                })
                .detach();
        })
    };
    window.open_dialog(cx, move |dialog, window, cx| {
        let ready = core_admin::valid_reason(&reason.read(cx).value()).is_some();
        let (enter, click) = (send.clone(), send.clone());
        dialog
            .title(t(title))
            .w(px(420.).min(window.viewport_size().width - px(32.)))
            .overlay_closable(true)
            .on_ok(|_, _, _| false)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .on_action(move |_: &Enter, window, cx| enter(window, cx))
                    .child(div().text_size(fs(14.)).text_color(rgb(0xB9B3D6)).child(t(body)))
                    .child(Input::new(&reason).aria_label(t("report.reason"))),
            )
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("cancel")
                            .label(t("actions.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("send")
                            .label(t("report.send"))
                            .primary()
                            .disabled(!ready)
                            .on_click(move |_, window, cx| click(window, cx)),
                    ),
            )
    });
    focus.update(cx, |input, cx| input.focus(window, cx));
}

fn sent_key(sent: &Answer) -> &'static str {
    match sent {
        Ok(()) => "report.sent",
        Err(error) => match core_admin::error_key(&error.code) {
            "admin.failed" => "report.failed",
            key => key,
        },
    }
}

/// A muted line in place of a list: loading, empty, an error.
fn note(id: impl Into<ElementId>, text: &'static str) -> impl IntoElement {
    div().text_color(rgb(style::MUTED)).child(Row::new(id, text))
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_failed_report_says_why_when_the_server_does() {
        assert_eq!(sent_key(&Ok(())), "report.sent");
        assert_eq!(sent_key(&Err(AdminError::new("whatever"))), "report.failed");
    }

    #[test]
    fn a_date_that_is_not_one_shows_as_it_came() {
        assert_eq!(date("yesterday"), "yesterday");
        assert!(date("2026-10-07T12:00:00Z").ends_with("2026"));
        assert!(date_time("2026-10-07T12:00:00Z").contains(":00"));
    }
}
