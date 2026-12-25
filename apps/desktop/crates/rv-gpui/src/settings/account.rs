//! My account on Rocket.Chat, Mattermost, Slack and Teams: presence and status
//! text, notifications, the profile editor, Mattermost's conversation list,
//! and the lock of the encrypted rooms.

use gpui_kit::component::Disableable;
use gpui_kit::component::input::InputState;
use rv_core::account::{Me, STATUSES, basic_info_changes, needs_password};
use rv_core::mattermost::directory::NameFormat;
use rv_core::rest::RestError;
use rv_core::session::two_factor_code;

use super::*;
use crate::form::{ButtonRow, PageId, Row, TextRow, flat_button};
use crate::media::{self, Provider};
use crate::ui::toast;
use crate::widgets::{self, TileSize};

const NAME_FORMATS: [(NameFormat, &str); 3] = [
    (NameFormat::FullName, "settings.name_full"),
    (NameFormat::NicknameFullName, "settings.name_nickname_full"),
    (NameFormat::Username, "settings.name_username"),
];

/// Mattermost's own values: "all" is 10000, as its web app writes it.
const DM_LIMITS: [usize; 5] = [10000, 10, 15, 20, 40];

/// The conversation list's settings, kept on the server and shared with
/// kChat's own apps.
struct List {
    name: usize,
    limit: usize,
    locked: bool,
}

pub(super) struct Account {
    host: Host,
    session: Arc<Session>,
    /// None until the server said who I am: nothing is written before.
    me: Option<Me>,
    status: usize,
    status_text: Entity<InputState>,
    notify: usize,
    list: Option<List>,
}

impl Account {
    pub(super) fn new(host: &Host, session: Arc<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let status_text = cx.new(|cx| InputState::new(window, cx));
        cx.observe(&status_text, |_, _, cx| cx.notify()).detach();
        let mut this = Account { host: host.clone(), session, me: None, status: 0, status_text, notify: 0, list: None };
        this.load(window, cx);
        if this.session.info.mattermost.is_some() {
            this.load_list(window, cx);
        }
        this
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (session, this) = (self.session.clone(), cx.weak_entity());
        let answer = async move { session.me().await };
        let done = move |found: Result<Me, RestError>, window: &mut Window, cx: &mut App| {
            let Ok(found) = found else { return toast(t("info.failed"), window, cx) };
            let _ = this.update(cx, |this, cx| {
                this.status = position(&STATUSES, &found.status);
                this.notify = position(&NOTIFICATION_CHOICES, &found.desktop_notifications);
                this.status_text.update(cx, |text, cx| text.set_value(found.status_text.clone(), window, cx));
                this.me = Some(found);
                cx.notify();
            });
        };
        self.host.work(answer, done, window, cx);
    }

    fn load_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (session, this) = (self.session.clone(), cx.weak_entity());
        self.host.work(
            async move { session.sidebar_settings().await },
            move |found, window, cx| {
                let Ok(found) = found else { return toast(t("settings.save_failed"), window, cx) };
                let _ = this.update(cx, |this, cx| {
                    this.list = Some(List {
                        name: NAME_FORMATS.iter().position(|(format, _)| *format == found.name_format).unwrap_or(0),
                        limit: DM_LIMITS.iter().position(|limit| *limit == found.dm_limit).unwrap_or(3),
                        locked: found.name_locked,
                    });
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn save_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(me) = &mut self.me else { return };
        let (session, status) = (self.session.clone(), STATUSES[self.status]);
        let text = self.status_text.read(cx).value().to_string();
        me.status_text.clone_from(&text);
        self.host.save(async move { session.set_status(status, &text).await }, "settings.save_failed", window, cx);
        cx.notify();
    }

    fn save_notify(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.notify = at;
        cx.notify();
        let (session, value) = (self.session.clone(), serde_json::json!(NOTIFICATION_CHOICES[at]));
        self.host.save(
            async move { session.set_preference("desktopNotifications", value).await },
            "settings.save_failed",
            window,
            cx,
        );
    }

    fn save_list(&self, name: Option<NameFormat>, limit: Option<usize>, window: &Window, cx: &mut Context<Self>) {
        cx.notify();
        let session = self.session.clone();
        self.host.save(
            async move { session.set_sidebar_settings(name, limit).await },
            "settings.save_failed",
            window,
            cx,
        );
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(me) = self.me.clone() else { return };
        let (host, session, account) = (self.host.clone(), self.session.clone(), cx.weak_entity());
        let editor = cx.new(|cx| Editor::new(host, session, account, me, window, cx));
        let page = self.host.push(t("settings.edit_profile"), editor.clone(), cx);
        editor.update(cx, |editor, _| editor.page = Some(page));
    }

    pub(super) fn notifications(&mut self, cx: &mut Context<Self>) -> Group {
        let pick = cx.listener(|this, at: &usize, window, cx| this.save_notify(*at, window, cx));
        let labels = NOTIFICATION_CHOICES.map(|choice| t(&format!("settings.notify_{choice}")));
        Group::titled(t("settings.notifications")).child(
            ChoiceRow::new("notify", t("settings.desktop_notifications"), labels, self.notify, pick)
                .disabled(self.me.is_none()),
        )
    }

    fn list_group(&self, cx: &Context<Self>) -> Group {
        let group = Group::titled(t("settings.sidebar")).description(t("settings.sidebar_help"));
        let off = self.list.is_none();
        let list = self.list.as_ref().unwrap_or(&List { name: 0, limit: 0, locked: false });
        let pick_name = cx.listener(|this, at: &usize, window, cx| {
            if let Some(list) = &mut this.list {
                list.name = *at;
            }
            this.save_list(Some(NAME_FORMATS[*at].0), None, window, cx);
        });
        let pick_limit = cx.listener(|this, at: &usize, window, cx| {
            if let Some(list) = &mut this.list {
                list.limit = *at;
            }
            this.save_list(None, Some(DM_LIMITS[*at]), window, cx);
        });
        let limits =
            DM_LIMITS.map(|limit| if limit >= 10000 { t("settings.dm_all").to_owned() } else { limit.to_string() });
        group
            .child(
                ChoiceRow::new(
                    "name-format",
                    t("settings.name_format"),
                    NAME_FORMATS.map(|(_, key)| t(key)),
                    list.name,
                    pick_name,
                )
                .subtitle(if list.locked { t("settings.name_locked") } else { "" })
                .disabled(off || list.locked),
            )
            .child(ChoiceRow::new("dm-limit", t("settings.dm_limit"), limits, list.limit, pick_limit).disabled(off))
    }
}

impl Render for Account {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let info = &self.session.info;
        let photo = photo(&self.session, &info.username, window, cx);
        let shown = self.me.as_ref().map(|me| me.name.clone()).filter(|name| !name.is_empty());
        let edit = act(cx, Self::edit);
        let pick = cx.listener(|this, at: &usize, window, cx| {
            this.status = *at;
            this.save_status(window, cx);
        });
        let off = self.me.is_none();
        let saved = self.me.as_ref().map_or_else(String::new, |me| me.status_text.clone());
        form::page()
            .child(
                Group::new().child(
                    Row::new("me", shown.unwrap_or_else(|| info.username.clone()))
                        .subtitle(format!("@{} · {}", info.username, host_of(&info.base_url)))
                        .prefix(photo)
                        .suffix(
                            flat_button("edit", t("settings.edit_profile"))
                                .disabled(off)
                                .on_click(move |_, window, cx| edit(window, cx)),
                        ),
                ),
            )
            .child(
                Group::titled(t("settings.status"))
                    .child(
                        ChoiceRow::new(
                            "presence",
                            t("settings.presence"),
                            STATUSES.map(|status| t(&format!("presence.{status}"))),
                            self.status,
                            pick,
                        )
                        .disabled(off),
                    )
                    .child(
                        TextRow::new("status-text", t("settings.status_text"), &self.status_text)
                            .disabled(off)
                            .on_apply(saved, act(cx, Self::save_status)),
                    ),
            )
            .children(info.mattermost.is_some().then(|| self.list_group(cx)))
    }
}

fn photo(session: &Arc<Session>, username: &str, window: &Window, cx: &mut App) -> Div {
    let provider = Provider::RocketChat(session.clone());
    let photo = media::image(&provider, &session.user_avatar(username), window, cx);
    widgets::tile(username, widgets::initial(username), TileSize::Room, false, photo)
}

/// Name, username, email, bio and photo. Username and email changes ask for
/// the current password, and maybe a second factor.
struct Editor {
    host: Host,
    session: Arc<Session>,
    account: WeakEntity<Account>,
    me: Me,
    page: Option<PageId>,
    name: Entity<InputState>,
    username: Entity<InputState>,
    email: Entity<InputState>,
    bio: Entity<InputState>,
    password: Entity<InputState>,
    code: Entity<InputState>,
    /// The method of the second factor the server asked for.
    challenge: Option<String>,
    busy: bool,
}

impl Editor {
    fn new(
        host: Host,
        session: Arc<Session>,
        account: WeakEntity<Account>,
        me: Me,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut field = |value: &str, masked: bool| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(value.to_owned()).masked(masked));
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        };
        Editor {
            name: field(&me.name, false),
            username: field(&me.username, false),
            email: field(&me.email, false),
            bio: field(&me.bio, false),
            password: field("", true),
            code: field("", false),
            host,
            session,
            account,
            me,
            page: None,
            challenge: None,
            busy: false,
        }
    }

    fn changes(&self, cx: &App) -> serde_json::Map<String, serde_json::Value> {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let after = Me {
            name: text(&self.name),
            username: text(&self.username),
            email: text(&self.email),
            bio: text(&self.bio),
            ..self.me.clone()
        };
        basic_info_changes(&self.me, &after)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let data = self.changes(cx);
        if data.is_empty() {
            return self.host.pop(cx);
        }
        self.busy = true;
        cx.notify();
        let password = needs_password(&data).then(|| self.password.read(cx).value().to_string());
        let code = self.code.read(cx).value();
        let two_factor = self.challenge.as_ref().map(|method| two_factor_code(method, code.trim()));
        let (session, this, host) = (self.session.clone(), cx.weak_entity(), self.host.clone());
        let (page, account) = (self.page, self.account.clone());
        self.host.work(
            async move { session.update_basic_info(data, password.as_deref(), two_factor).await },
            move |done, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    cx.notify();
                });
                match done {
                    Ok(()) => {
                        toast(t("settings.saved"), window, cx);
                        if let Some(page) = page {
                            host.pop_if(page, cx);
                        }
                        let _ = account.update(cx, |account, cx| account.load(window, cx));
                    }
                    Err(RestError { two_factor: Some(challenge), .. }) => {
                        let _ = this.update(cx, |this, cx| {
                            this.challenge = Some(challenge.method.clone());
                            this.code.update(cx, |code, cx| code.focus(window, cx));
                        });
                        toast(t("settings.code_needed"), window, cx);
                    }
                    Err(_) => toast(t("settings.save_failed"), window, cx),
                }
            },
            window,
            cx,
        );
    }

    fn change_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (session, host) = (self.session.clone(), self.host.clone());
        self.host.pick_file(
            t("settings.photo_change"),
            move |path, window, cx| {
                let done = async move {
                    let Some((_, mime)) = read_picture(path.clone()).await else { return false };
                    session.set_avatar(&path, mime).await.is_ok()
                };
                host.work(done, photo_saved, window, cx);
            },
            window,
            cx,
        );
    }

    fn remove_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.clone();
        self.host.work(async move { session.reset_avatar().await.is_ok() }, photo_saved, window, cx);
    }
}

fn photo_saved(done: bool, window: &mut Window, cx: &mut App) {
    toast(t(if done { "settings.saved" } else { "settings.save_failed" }), window, cx);
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let photo = photo(&self.session, &self.me.username, window, cx);
        let enter = act(cx, Self::save);
        let enter = Rc::new(enter);
        let row = |id: &'static str, key: &str, input: &Entity<InputState>| {
            let enter = enter.clone();
            TextRow::new(id, t(key), input).disabled(self.busy).on_enter(move |window, cx| enter(window, cx))
        };
        let changed = needs_password(&self.changes(cx));
        form::page()
            .child(
                Group::new().child(
                    Row::new("photo", t("settings.photo"))
                        .prefix(photo)
                        .suffix(
                            flat_button("change", t("settings.photo_change"))
                                .on_click(cx.listener(|this, _, window, cx| this.change_photo(window, cx))),
                        )
                        .suffix(
                            flat_button("remove", t("settings.photo_remove"))
                                .on_click(cx.listener(|this, _, window, cx| this.remove_photo(window, cx))),
                        ),
                ),
            )
            .child(
                Group::new()
                    .child(row("name", "settings.name", &self.name))
                    .child(row("username", "settings.username", &self.username))
                    .child(row("email", "settings.email", &self.email))
                    .child(row("bio", "info.bio", &self.bio))
                    .children(changed.then(|| row("password", "settings.current_password", &self.password).masked()))
                    .children(self.challenge.is_some().then(|| row("code", "settings.code", &self.code))),
            )
            .child(
                Group::new().child(
                    ButtonRow::new("save", t("settings.save"), act(cx, Self::save)).suggested().disabled(self.busy),
                ),
            )
    }
}

/// The encrypted rooms of a Rocket.Chat account: locked or not on this machine.
struct Encryption {
    host: Host,
    session: Arc<Session>,
}

pub(super) fn encryption(host: &Host, session: Arc<Session>, cx: &mut App) -> AnyView {
    let host = host.clone();
    cx.new(|_| Encryption { host, session }).into()
}

impl Render for Encryption {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let unlocked = self.session.e2e_unlocked();
        let flip = cx.listener(|this, _, window, cx| {
            if this.session.e2e_unlocked() {
                this.session.e2e_lock();
                return cx.notify();
            }
            this.host.close(window, cx);
            crate::unlock::ask(&this.session, window, cx);
        });
        form::page().child(
            Group::new().child(
                Row::new("e2e", t("e2e.status"))
                    .subtitle(t(if unlocked { "e2e.unlocked" } else { "e2e.locked" }))
                    .suffix(flat_button("flip", t(if unlocked { "e2e.lock" } else { "e2e.unlock" })).on_click(flip)),
            ),
        )
    }
}
