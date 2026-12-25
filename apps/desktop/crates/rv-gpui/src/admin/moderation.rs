//! Reported messages and reported accounts; an item opens its reasons and actions.

use gpui_kit::prelude::FluentBuilder;
use rv_core::admin::{ReportedMessage, ReportedUser, ReportedUserDetails};
use rv_desktop::i18n::tn;

use super::listing::Listing;
use super::*;
use crate::assets::icon;
use crate::form::{self, ButtonRow};
use crate::ui::Tasks;

/// The two lists, read again once an action went through.
#[derive(Clone)]
struct Lists {
    messages: Entity<Listing<ReportedMessage>>,
    accounts: Entity<Listing<ReportedUser>>,
}

impl Lists {
    fn reload(&self, cx: &mut App) {
        self.messages.update(cx, |list, cx| list.reload(cx));
        self.accounts.update(cx, |list, cx| list.reload(cx));
    }
}

struct Moderation {
    screen: Screen,
    lists: Lists,
}

pub(super) fn page(screen: Screen, _: &mut Window, cx: &mut App) -> AnyView {
    let lists = Lists {
        messages: Listing::new(
            &screen.admin,
            "admin.nothing_reported",
            |admin, after, _| Box::pin(async move { admin.reported_messages(after.as_deref()).await }),
            cx,
        ),
        accounts: Listing::new(
            &screen.admin,
            "admin.nothing_reported",
            |admin, after, _| Box::pin(async move { admin.reported_users(after.as_deref()).await }),
            cx,
        ),
    };
    cx.new(|cx| {
        cx.observe(&lists.messages, |_, _, cx| cx.notify()).detach();
        cx.observe(&lists.accounts, |_, _, cx| cx.notify()).detach();
        Moderation { screen, lists }
    })
    .into()
}

fn message_title(item: &ReportedMessage) -> String {
    if item.deleted {
        t("admin.message_deleted").to_owned()
    } else if item.encrypted {
        t("admin.encrypted_message").to_owned()
    } else {
        item.text.clone()
    }
}

/// Who wrote it, where, and `end`.
fn message_origin(item: &ReportedMessage, end: &str) -> String {
    format!("{} · {} · {end}", item.author.shown(), tf("admin.in_room", &[("room", &item.room.name)]))
}

fn chevron() -> impl IntoElement {
    icon(IconName::ChevronRight).size(px(16.))
}

impl Render for Moderation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (screen, lists) = (&self.screen, &self.lists);
        let messages = lists.messages.update(cx, |list, cx| {
            let rows: Vec<AnyElement> = list
                .items
                .iter()
                .enumerate()
                .map(|(at, item)| {
                    let (screen, lists, opened) = (screen.clone(), lists.clone(), item.clone());
                    Row::new(("message", at), message_title(item))
                        .title_lines(2)
                        .subtitle(message_origin(item, &tn("admin.reports_count", count(item.count))))
                        .suffix(chevron())
                        .on_click(move |window, cx| {
                            Subject::Message(opened.clone()).open(&screen, &lists, window, cx);
                        })
                        .into_any_element()
                })
                .collect();
            Group::titled(t("admin.reported_messages")).children(rows).children(list.tail("messages", cx))
        });
        let accounts = lists.accounts.update(cx, |list, cx| {
            let mut rows = Vec::new();
            for (at, item) in list.items.iter().enumerate() {
                let user = &item.user;
                let tile = avatar(screen, &user.username, user.avatar.as_deref(), TileSize::Message, window, cx);
                let (screen, lists, opened) = (screen.clone(), lists.clone(), item.clone());
                rows.push(
                    Row::new(("account", at), shown_name(user))
                        .subtitle(format!("@{} · {}", user.username, tn("admin.reports_count", count(item.count))))
                        .prefix(tile)
                        .suffix(chevron())
                        .on_click(move |window, cx| {
                            Subject::Account(opened.clone()).open(&screen, &lists, window, cx);
                        })
                        .into_any_element(),
                );
            }
            Group::titled(t("admin.reported_users")).children(rows).children(list.tail("accounts", cx))
        });
        form::page().child(messages).child(accounts)
    }
}

#[derive(Clone)]
enum Subject {
    Message(ReportedMessage),
    Account(ReportedUser),
}

struct ItemPage {
    screen: Screen,
    lists: Lists,
    subject: Subject,
    /// None until the server answered.
    reasons: Option<Result<ReportedUserDetails, AdminError>>,
    page: Option<PageId>,
}

impl Subject {
    fn open(self, screen: &Screen, lists: &Lists, window: &mut Window, cx: &mut App) {
        let title = match self {
            Subject::Message(_) => "admin.reported_messages",
            Subject::Account(_) => "admin.reported_users",
        };
        let page = cx.new(|cx| {
            let (admin, subject) = (screen.admin.clone(), self.clone());
            cx.work_in(
                window,
                async move {
                    match subject {
                        Subject::Message(item) => {
                            let reports = admin.message_reports(&item).await?;
                            Ok(ReportedUserDetails { reports, active: None })
                        }
                        Subject::Account(item) => admin.user_reports(&item).await,
                    }
                },
                |this: &mut ItemPage, reasons, _, cx| {
                    this.reasons = Some(reasons);
                    cx.notify();
                },
            );
            ItemPage { screen: screen.clone(), lists: lists.clone(), subject: self, reasons: None, page: None }
        });
        let id = screen.host.push(t(title), page.clone(), cx);
        page.update(cx, |page, _| page.page = Some(id));
    }
}

impl ItemPage {
    fn done(&self) -> Option<Done> {
        let lists = self.lists.clone();
        Some(finish(&self.screen.host, self.page?, move |cx| lists.reload(cx)))
    }

    fn dismiss(&mut self, window: &Window, cx: &App) {
        let Some(done) = self.done() else { return };
        let (admin, subject) = (self.screen.admin.clone(), self.subject.clone());
        self.screen.host.work(
            async move {
                match subject {
                    Subject::Message(item) => admin.dismiss_message_reports(&item).await,
                    Subject::Account(item) => admin.dismiss_user_reports(&item).await,
                }
            },
            move |answer, window, cx| done(answer, window, cx),
            window,
            cx,
        );
    }

    /// Deletes the message, or, when Rocket.Chat cannot reach its room, all the
    /// reported messages of its author, asked explicitly.
    fn delete(&mut self, window: &mut Window, cx: &mut App) {
        let (Some(done), Subject::Message(item)) = (self.done(), &self.subject) else { return };
        let (host, admin, item) = (self.screen.host.clone(), self.screen.admin.clone(), item.clone());
        confirm(
            t("admin.delete_message"),
            t("admin.delete_message_body"),
            t("actions.delete"),
            true,
            move |window, cx| {
                let (h, a, i, done) = (host.clone(), admin.clone(), item.clone(), done.clone());
                let (admin, item) = (admin.clone(), item.clone());
                host.work(
                    async move { admin.delete_reported_message(&item).await },
                    move |answer: Answer, window, cx| {
                        let bulk = match &answer {
                            Err(error) if error.code == "moderation_bulk_only" => error.count,
                            _ => None,
                        };
                        match bulk {
                            Some(n) => delete_all_of_author(h, a, i, n, done, window, cx),
                            None => done(answer, window, cx),
                        }
                    },
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    fn deactivate(&mut self, window: &mut Window, cx: &mut App) {
        let Some(done) = self.done() else { return };
        let (host, admin, subject) = (self.screen.host.clone(), self.screen.admin.clone(), self.subject.clone());
        let title = match subject {
            Subject::Message(_) => "admin.deactivate_author",
            Subject::Account(_) => "admin.deactivate",
        };
        let work: Work = Rc::new(move |relinquish| {
            let (admin, subject) = (admin.clone(), subject.clone());
            Box::pin(async move {
                match subject {
                    Subject::Message(item) => admin.deactivate_author(&item, relinquish).await,
                    Subject::Account(item) => admin.set_active(&item.user, false, relinquish).await.map(|_| ()),
                }
            })
        });
        confirm(
            t(title),
            t("admin.deactivate_body"),
            t("admin.deactivate"),
            true,
            move |window, cx| relinquishing(&host, work.clone(), done.clone(), window, cx),
            window,
            cx,
        );
    }

    /// The reported account or author can be deactivated. Rocket.Chat's list
    /// does not say whether an account is active: offered until the reasons
    /// say it no longer is.
    fn can_deactivate(&self) -> bool {
        let me = self.screen.admin.my_id();
        match &self.subject {
            Subject::Message(item) => !item.author.deleted && item.author.id != me,
            Subject::Account(item) => {
                let told = self.reasons.as_ref().and_then(|r| r.as_ref().ok()).and_then(|details| details.active);
                item.user.id != me && item.active != Some(false) && told != Some(false)
            }
        }
    }

    fn reasons(&self) -> Group {
        let group = Group::titled(t("admin.reasons"));
        match &self.reasons {
            None => group.child(note("reasons", t("crypto.loading"))),
            Some(Err(error)) => group.child(note("reasons", error_text(error))),
            Some(Ok(details)) => group.children(details.reports.iter().enumerate().map(|(at, report)| {
                Row::new(("reason", at), report.reason.clone()).subtitle(format!(
                    "{} · {}",
                    tf("admin.reported_by", &[("name", &report.reporter.shown())]),
                    date(&report.at)
                ))
            })),
        }
    }
}

fn delete_all_of_author(
    host: Host,
    admin: Admin,
    item: ReportedMessage,
    n: u64,
    done: Done,
    window: &mut Window,
    cx: &mut App,
) {
    confirm(
        t("admin.bulk_delete_title"),
        tf("admin.bulk_delete_body", &[("count", &tn("admin.message_count", count(n)))]),
        t("admin.bulk_delete"),
        true,
        move |window, cx| {
            let (admin, item, done) = (admin.clone(), item.clone(), done.clone());
            host.work(
                async move { admin.delete_author_reported_messages(&item).await },
                move |answer, window, cx| done(answer, window, cx),
                window,
                cx,
            );
        },
        window,
        cx,
    );
}

impl Render for ItemPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id: &'static str, key: &str, run: fn(&mut Self, &mut Window, &mut App)| {
            ButtonRow::new(id, t(key), form::act(cx, move |this, window, cx| run(this, window, cx)))
        };
        let mut actions =
            Group::new().child(button("dismiss", "admin.dismiss", |this, window, cx| this.dismiss(window, cx)));
        let mut deactivate = "admin.deactivate";
        let mut deletable = false;
        if let Subject::Message(item) = &self.subject {
            deactivate = "admin.deactivate_author";
            deletable = !item.deleted;
        }
        actions = actions
            .when(deletable, |group| {
                group.child(
                    button("delete", "admin.delete_message", |this, window, cx| this.delete(window, cx)).danger(),
                )
            })
            .when(self.can_deactivate(), |group| {
                group.child(button("deactivate", deactivate, |this, window, cx| this.deactivate(window, cx)).danger())
            });
        let head = match &self.subject {
            Subject::Message(item) => Group::titled(t("admin.message")).child(
                Row::new("message", message_title(item)).subtitle(message_origin(item, &date(&item.created_at))),
            ),
            Subject::Account(item) => person_group(&self.screen, &item.user, window, cx),
        };
        form::page().child(head).child(self.reasons()).child(actions)
    }
}
