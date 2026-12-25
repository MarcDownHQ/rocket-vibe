//! Bot accounts (RFC 0003, `docs/protocol/BOTS.md`): the bots I own, with
//! their scopes (each one's API read from the server's own gate table) and
//! their keys. A new key shows once, in a dialog, and is never kept.

use gpui_kit::component::Disableable;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::InputState;
use rv_core::native::Error;
use rv_core::native::bots::{self, Bot, BotKey, BotKeyCreated, BotReference, BotScope};
use rv_desktop::i18n::{tf, tn};
use rv_desktop::on_tokio;

use super::*;
use crate::admin::date_time;
use crate::assets::icon;
use crate::form::{ButtonRow, ExpanderRow, NumberRow, PageId, Row, TextRow, copyable, flat_button, note};
use crate::style::{self, fs, readable};
use crate::ui::{self, confirm, icon_button, toast};
use crate::widgets::{self, TileSize};

const KEY_DAYS: std::ops::RangeInclusive<i64> = 0..=bots::KEY_DAYS as i64;

fn error_text(error: &Error) -> &'static str {
    t(bots::failure_key(error))
}

/// My bots, then "Create a bot" when I may.
struct Bots {
    host: Host,
    session: Arc<NativeSession>,
    /// The security category has a recent sign-in to offer.
    security: bool,
    /// None while they load.
    mine: Option<Result<Vec<Bot>, &'static str>>,
    can_create: bool,
    reference: Option<BotReference>,
}

pub(super) fn page(
    host: &Host,
    session: Arc<NativeSession>,
    security: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let host = host.clone();
    let page = cx.new(|_| Bots { host, session, security, mine: None, can_create: false, reference: None });
    page.update(cx, |page, cx| page.reload(window, cx));
    page.into()
}

impl Bots {
    /// Reads my bots, whether I may create one and the API reference again.
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mine = None;
        cx.notify();
        let s = self.session.clone();
        let this = cx.weak_entity();
        self.host.work(
            async move {
                let mine = s.bots().await;
                let can = s.can_create_bot().await.unwrap_or(false);
                let reference = s.bot_reference().await.ok();
                (mine, can, reference)
            },
            move |(mine, can, reference), _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.mine = Some(mine.map_err(|error| error_text(&error)));
                    this.can_create = can;
                    this.reference = reference.or(this.reference.take());
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bots = cx.entity();
        let page = cx.new(|cx| {
            let mut field = || cx.new(|cx| InputState::new(window, cx));
            Create {
                username: field(),
                name: field(),
                description: field(),
                scopes: Vec::new(),
                busy: false,
                page: None,
                bots,
            }
        });
        let id = self.host.push(t("bots.create"), page.clone(), cx);
        page.update(cx, |page, _| page.page = Some(id));
    }

    fn detail(&mut self, bot: Bot, window: &mut Window, cx: &mut Context<Self>) {
        let (bots, title) = (cx.entity(), format!("@{}", bot.user.username));
        let page = cx.new(|cx| {
            let mut field = |value: String| cx.new(|cx| InputState::new(window, cx).default_value(value));
            Detail {
                name: field(bot.user.display_name.clone()),
                description: field(bot.description.clone()),
                label: field(String::new()),
                days: form::number_input(0, KEY_DAYS, window, cx),
                scopes: bot.scopes.clone(),
                bot,
                host: self.host.clone(),
                session: self.session.clone(),
                keys: None,
                saving: false,
                sending: false,
                making: false,
                page: None,
                bots,
            }
        });
        let id = self.host.push(title, page.clone(), cx);
        page.update(cx, |page, cx| {
            page.page = Some(id);
            page.load_keys(window, cx);
        });
    }

    fn row(&self, bot: &Bot, window: &Window, cx: &mut Context<Self>) -> Row {
        let subtitle = format!("@{} · {}", bot.user.username, tn("bots.keys_count", i64::from(bot.live_keys)));
        let photo = photo(&self.session, bot, TileSize::Message, window, cx);
        let shown = bot.clone();
        let mut row = Row::new(SharedString::from(bot.user.id.clone()), bot.user.display_name.clone())
            .subtitle(subtitle)
            .prefix(photo)
            .suffix(widgets::bot_badge());
        if bot.disabled {
            row = row.suffix(widgets::badge(t("bots.disabled"), "deactivated"));
        }
        row.suffix(icon(IconName::ChevronRight).size(px(16.)))
            .on_click(act(cx, move |this, window, cx| this.detail(shown.clone(), window, cx)))
    }
}

impl Render for Bots {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> = match &self.mine {
            None => vec![note("loading", t("bots.loading")).into_any_element()],
            Some(Err(why)) => vec![note("error", *why).into_any_element()],
            Some(Ok(mine)) if mine.is_empty() => vec![note("empty", t("bots.empty")).into_any_element()],
            Some(Ok(mine)) => mine.iter().map(|bot| self.row(bot, window, cx).into_any_element()).collect(),
        };
        let last = self.mine.is_some().then(|| {
            if self.can_create {
                ButtonRow::new("create", t("bots.create"), act(cx, Self::create))
                    .start_icon(IconName::Plus)
                    .into_any_element()
            } else {
                note("closed", t("bots.closed")).into_any_element()
            }
        });
        form::page().child(
            Group::titled(t("bots.title"))
                .description(t("bots.intro"))
                .suffix(
                    icon_button("refresh", IconName::RefreshCw, t("security.refresh"))
                        .on_click(cx.listener(|this, _, window, cx| this.reload(window, cx))),
                )
                .children(rows)
                .children(last),
        )
    }
}

/// The bot's tile: its real photo once loaded, as people's photos are drawn.
fn photo(session: &Arc<NativeSession>, bot: &Bot, size: TileSize, window: &Window, cx: &mut App) -> Div {
    let chat = Chat::Native(session.clone());
    let photo = bot.avatar_file_id.as_deref().and_then(|id| widgets::native_photo(&chat, id, window, cx));
    widgets::tile(&bot.user.username, widgets::initial(&bot.user.username), size, false, photo)
}

/// One scope's API: its routes, method and path, as the server admits them.
fn api_rows(reference: Option<&BotReference>, scope: Option<BotScope>) -> Vec<Div> {
    let routes = reference.map(|reference| bots::routes(reference, scope)).unwrap_or_default();
    routes
        .iter()
        .enumerate()
        .map(|(at, route)| {
            div().font_family(style::mono()).text_size(fs(13.)).child(Row::new(("route", at), bots::route_text(route)))
        })
        .collect()
}

/// The scopes ticked, in the order the server lists them.
fn toggled(scopes: &[BotScope], scope: BotScope, on: bool) -> Vec<BotScope> {
    BotScope::ALL.into_iter().filter(|other| if *other == scope { on } else { scopes.contains(other) }).collect()
}

/// The scopes to tick, each with its API, then what every key may do and what
/// stays closed.
fn scope_group(
    reference: Option<&BotReference>,
    selected: &[BotScope],
    toggle: impl Fn(BotScope, bool, &mut Window, &mut App) + 'static,
) -> Group {
    let toggle = Rc::new(toggle);
    let rows = BotScope::ALL.into_iter().map(|scope| {
        let (toggle, title) = (toggle.clone(), t(bots::scope_key(scope)));
        ExpanderRow::new(scope.as_str(), title)
            .subtitle(format!("{} · {}", scope.as_str(), t("bots.api")))
            .prefix(
                Checkbox::new("check")
                    .checked(selected.contains(&scope))
                    .accessibility_label(title)
                    .on_change(move |on, window, cx| toggle(scope, *on, window, cx)),
            )
            .children(api_rows(reference, Some(scope)))
    });
    let always = ExpanderRow::new("always", t("bots.scope.always"))
        .subtitle(t("bots.api"))
        .prefix(icon(IconName::Check).size(px(16.)))
        .children(api_rows(reference, None));
    let mut closed = t("bots.closed_routes").to_owned();
    if let Some(r) = reference {
        closed.push(' ');
        closed.push_str(&tf(
            "bots.budgets",
            &[("sends", &r.sends_per_minute.to_string()), ("direct", &r.direct_per_minute.to_string())],
        ));
    }
    Group::titled(t("bots.scopes")).description(closed).children(rows).child(always)
}

/// The form of a new bot: username, display name, description, scopes.
struct Create {
    bots: Entity<Bots>,
    page: Option<PageId>,
    username: Entity<InputState>,
    name: Entity<InputState>,
    description: Entity<InputState>,
    scopes: Vec<BotScope>,
    busy: bool,
}

impl Create {
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        cx.notify();
        let text = |input: &Entity<InputState>| input.read(cx).value().to_string();
        let (user, display, about) = (text(&self.username), text(&self.name), text(&self.description));
        let (chosen, page, bots) = (self.scopes.clone(), self.page, self.bots.clone());
        let (host, s) = {
            let bots = self.bots.read(cx);
            (bots.host.clone(), bots.session.clone())
        };
        let (this, h) = (cx.weak_entity(), host.clone());
        host.work(
            async move { s.create_bot(&user, &display, &about, &chosen).await },
            move |made, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    cx.notify();
                });
                match made {
                    Ok(bot) => {
                        if let Some(page) = page {
                            h.pop_if(page, cx);
                        }
                        bots.update(cx, |bots, cx| {
                            bots.reload(window, cx);
                            bots.detail(bot, window, cx);
                        });
                    }
                    Err(error) => toast(error_text(&error), window, cx),
                }
            },
            window,
            cx,
        );
    }
}

impl Render for Create {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let toggle = move |scope, on, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.scopes = toggled(&this.scopes, scope, on);
                cx.notify();
            });
        };
        let scopes = scope_group(self.bots.read(cx).reference.as_ref(), &self.scopes, toggle);
        form::page()
            .child(
                Group::new()
                    .child(TextRow::new("username", t("bots.username"), &self.username))
                    .child(TextRow::new("name", t("bots.display_name"), &self.name))
                    .child(TextRow::new("description", t("bots.description"), &self.description)),
            )
            .child(scopes)
            .child(Group::new().child(
                ButtonRow::new("create", t("bots.create"), act(cx, Self::submit)).suggested().disabled(self.busy),
            ))
    }
}

/// One bot: its photo, description and scopes, its keys, and its deletion.
struct Detail {
    bots: Entity<Bots>,
    host: Host,
    session: Arc<NativeSession>,
    page: Option<PageId>,
    /// As the server last answered it: only a changed name is sent.
    bot: Bot,
    name: Entity<InputState>,
    description: Entity<InputState>,
    scopes: Vec<BotScope>,
    /// None while they load.
    keys: Option<Result<Vec<BotKey>, &'static str>>,
    label: Entity<InputState>,
    days: Entity<InputState>,
    saving: bool,
    sending: bool,
    making: bool,
}

/// The display name to send: none when it is the one the server has.
fn renamed(typed: &str, saved: &str) -> Option<String> {
    Some(typed.trim()).filter(|typed| *typed != saved).map(str::to_owned)
}

impl Detail {
    fn reload_list(&self, window: &mut Window, cx: &mut App) {
        self.bots.update(cx, |bots, cx| bots.reload(window, cx));
    }

    /// Sends the new photo (None: removes it), then shows what the server kept.
    fn set_photo(&mut self, png: Option<Vec<u8>>, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.sending, true) {
            return;
        }
        cx.notify();
        let (s, id, removing) = (self.session.clone(), self.bot.user.id.clone(), png.is_none());
        let this = cx.weak_entity();
        self.host.work(
            async move { s.set_bot_avatar(&id, png.map(|bytes| ("image/png", bytes))).await },
            move |kept, window, cx| {
                let said = match &kept {
                    Ok(_) => t(if removing { "bots.photo_removed" } else { "bots.photo_saved" }),
                    Err(error) => error_text(error),
                };
                toast(said, window, cx);
                let _ = this.update(cx, |this, cx| {
                    this.sending = false;
                    if let Ok(bot) = kept {
                        this.bot.avatar_file_id = bot.avatar_file_id;
                        this.reload_list(window, cx);
                    }
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn change_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (this, host, session) = (cx.weak_entity(), self.host.clone(), self.session.clone());
        self.host.pick_file(
            t("settings.photo_change"),
            move |path, window, cx| {
                if session.is_closed() {
                    return;
                }
                let picture = async move {
                    tokio::task::spawn_blocking(move || super::native_profiles::photo_png(&path)).await.ok().flatten()
                };
                host.work(
                    picture,
                    move |png, window, cx| match png {
                        Some(png) => {
                            let _ = this.update(cx, |this, cx| this.set_photo(Some(png), window, cx));
                        }
                        None => toast(t("bots.error_invalid_avatar"), window, cx),
                    },
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.saving, true) {
            return;
        }
        cx.notify();
        let (s, id, chosen) = (self.session.clone(), self.bot.user.id.clone(), self.scopes.clone());
        let text = self.description.read(cx).value().to_string();
        let name = renamed(&self.name.read(cx).value(), &self.bot.user.display_name);
        let (this, bots) = (cx.weak_entity(), self.bots.clone());
        self.host.work(
            async move { s.update_bot(&id, name.as_deref(), Some(&text), Some(&chosen)).await },
            move |saved, window, cx| {
                let done = saved.as_ref().map(|_| ()).map_err(error_text);
                let _ = this.update(cx, |this, cx| {
                    this.saving = false;
                    if let Ok(bot) = saved {
                        this.bot.user.display_name = bot.user.display_name;
                    }
                    cx.notify();
                });
                toast(done.map_or_else(|why| why, |()| t("bots.saved")), window, cx);
                if done.is_ok() {
                    bots.update(cx, |bots, cx| bots.reload(window, cx));
                }
            },
            window,
            cx,
        );
    }

    fn load_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keys = None;
        cx.notify();
        let (s, id, this) = (self.session.clone(), self.bot.user.id.clone(), cx.weak_entity());
        self.host.work(
            async move { s.bot_keys(&id).await },
            move |keys, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.keys = Some(keys.map_err(|error| error_text(&error)));
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    /// Not through the dialog: the server made the key, which it never shows
    /// again, so it is shown even when the settings closed meanwhile.
    fn make_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(days) = form::number(&self.days, KEY_DAYS, cx) else { return };
        if std::mem::replace(&mut self.making, true) {
            return;
        }
        cx.notify();
        let expiry = u32::try_from(days).ok().filter(|days| *days > 0);
        let (s, id, name) = (self.session.clone(), self.bot.user.id.clone(), self.label.read(cx).value().to_string());
        let (session, host, this) = (self.session.clone(), self.host.clone(), cx.weak_entity());
        window
            .spawn(cx, async move |cx| {
                let made = on_tokio(async move { s.create_bot_key(&id, &name, expiry).await }).await;
                let _ = cx.update(|window, cx| {
                    let alive = host.alive();
                    let done = made.is_ok();
                    match made {
                        Ok(created) if alive || !session.is_closed() => {
                            show_key(created, &session.info.base_url, window, cx);
                        }
                        Err(error) if alive => toast(error_text(&error), window, cx),
                        _ => {}
                    }
                    let _ = this.update(cx, |this, cx| {
                        this.making = false;
                        cx.notify();
                        if done {
                            this.label.update(cx, |label, cx| label.set_value("", window, cx));
                            this.load_keys(window, cx);
                            this.reload_list(window, cx);
                        }
                    });
                });
            })
            .detach();
    }

    fn revoke(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        let (s, id, this) = (self.session.clone(), self.bot.user.id.clone(), cx.weak_entity());
        self.host.work(
            async move { s.revoke_bot_key(&id, &key).await },
            move |done, window, cx| match done {
                Ok(()) => {
                    let _ = this.update(cx, |this, cx| {
                        this.load_keys(window, cx);
                        this.reload_list(window, cx);
                    });
                }
                Err(error) => toast(error_text(&error), window, cx),
            },
            window,
            cx,
        );
    }

    fn ask_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let heading = tf("bots.delete_confirm", &[("name", &format!("@{}", self.bot.user.username))]);
        let run = act(cx, Self::delete);
        confirm(heading, t("bots.delete_body"), t("bots.delete"), true, run, window, cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (s, id) = (self.session.clone(), self.bot.user.id.clone());
        let (host, page, bots) = (self.host.clone(), self.page, self.bots.clone());
        self.host.work(
            async move { s.delete_bot(&id).await },
            move |done, window, cx| match done {
                Ok(()) => {
                    if let Some(page) = page {
                        host.pop_if(page, cx);
                    }
                    bots.update(cx, |bots, cx| bots.reload(window, cx));
                }
                Err(error) => toast(error_text(&error), window, cx),
            },
            window,
            cx,
        );
    }

    fn photo_group(&self, window: &Window, cx: &mut Context<Self>) -> Group {
        let tile = photo(&self.session, &self.bot, TileSize::Room, window, cx);
        Group::new().child(
            Row::new("photo", self.bot.user.display_name.clone())
                .subtitle(format!("@{}", self.bot.user.username))
                .prefix(tile)
                .suffix(
                    flat_button("change", t("settings.photo_change"))
                        .disabled(self.sending)
                        .on_click(cx.listener(|this, _, window, cx| this.change_photo(window, cx))),
                )
                .suffix(
                    flat_button("remove", t("settings.photo_remove"))
                        .disabled(self.sending || self.bot.avatar_file_id.is_none())
                        .on_click(cx.listener(|this, _, window, cx| this.set_photo(None, window, cx))),
                ),
        )
    }

    fn key_row(&self, key: &BotKey, cx: &Context<Self>) -> ExpanderRow {
        let expires = key.expires_at.as_deref().map_or_else(|| t("bots.key_never").to_owned(), date_time);
        let used = key.last_used_at.as_deref().map_or_else(|| t("bots.key_unused").to_owned(), date_time);
        let id = key.id.clone();
        let revoke = act(cx, move |_, window, cx| {
            let id = id.clone();
            let run = act(cx, move |this: &mut Self, window, cx| this.revoke(id.clone(), window, cx));
            let (title, body) = (t("bots.key_revoke_confirm"), t("bots.key_revoke_body"));
            confirm(title, body, t("bots.key_revoke"), true, run, window, cx);
        });
        let dates =
            [("bots.key_created", date_time(&key.created_at)), ("bots.key_expires", expires), ("bots.key_used", used)];
        ExpanderRow::new(SharedString::from(key.id.clone()), key.label.clone())
            .subtitle(format!("…{}", key.hint))
            .children(dates.map(|(title, value)| Row::new(title, t(title)).subtitle(value)))
            .child(ButtonRow::new("revoke", t("bots.key_revoke"), revoke).danger())
    }

    fn keys_group(&self, cx: &Context<Self>) -> Group {
        let group = Group::titled(t("bots.keys"));
        match &self.keys {
            None => group.child(note("loading", t("crypto.loading"))),
            Some(Err(why)) => group.child(note("error", *why)),
            Some(Ok(keys)) if keys.is_empty() => group.child(note("empty", t("bots.no_keys"))),
            Some(Ok(keys)) => group.children(keys.iter().map(|key| self.key_row(key, cx))),
        }
    }
}

impl Render for Detail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let toggle = move |scope, on, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.scopes = toggled(&this.scopes, scope, on);
                cx.notify();
            });
        };
        let photo = self.photo_group(window, cx);
        let mut about = Group::new()
            .description(tf("bots.owner", &[("owner", &self.bot.owner.username)]))
            .child(TextRow::new("name", t("bots.display_name"), &self.name))
            .child(TextRow::new("description", t("bots.description"), &self.description));
        if self.bot.disabled {
            about = about.suffix(widgets::badge(t("bots.disabled"), "deactivated"));
        }
        let bots = self.bots.read(cx);
        let security = bots.security;
        let scopes = scope_group(bots.reference.as_ref(), &self.scopes, toggle)
            .child(ButtonRow::new("save", t("settings.save"), act(cx, Self::save)).suggested().disabled(self.saving));
        let host = self.host.clone();
        let verify = security.then(|| {
            ButtonRow::new("verify", t("security.verify"), move |window, cx| host.select(SECURITY.0, window, cx))
        });
        form::page()
            .child(photo)
            .child(about)
            .child(scopes)
            .child(self.keys_group(cx))
            .child(
                Group::titled(t("bots.key_new"))
                    .child(TextRow::new("label", t("bots.key_label"), &self.label))
                    .child(NumberRow::new("days", t("bots.key_days"), &self.days))
                    .child(ButtonRow::new("make", t("bots.key_create"), act(cx, Self::make_key)).disabled(self.making))
                    .children(verify),
            )
            .child(Group::new().child(ButtonRow::new("delete", t("bots.delete"), act(cx, Self::ask_delete)).danger()))
    }
}

/// A secret shown once: copy it now, it will not be shown again. The text
/// lives only in this dialog.
struct Secret {
    once: &'static str,
    text: SharedString,
    example: Option<SharedString>,
}

pub(super) fn show_secret(
    title: &'static str,
    once: &'static str,
    text: String,
    example: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| Secret { once, text: text.into(), example: example.map(Into::into) });
    ui::dialog(title, 560., view, window, cx);
}

fn show_key(created: BotKeyCreated, base_url: &str, window: &mut Window, cx: &mut App) {
    let example = bots::example(base_url, &created.key);
    show_secret(t("bots.key_title"), t("bots.key_once"), created.key, Some(example), window, cx);
}

impl Render for Secret {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let example = self.example.clone().into_iter().flat_map(|example| {
            [
                div().font_weight(style::BOLD).child(readable(t("bots.example"))),
                copyable("copy-example", example),
                div().text_color(rgb(style::MUTED)).child(readable(t("bots.example_hint"))),
            ]
        });
        div()
            .id("secret")
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.))
            .text_size(fs(14.))
            .child(div().font_weight(style::BOLD).text_color(rgb(0xFFD166)).child(readable(self.once)))
            .child(copyable("copy-secret", self.text.clone()))
            .children(example)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn scopes_stay_in_the_server_order_whatever_the_ticking_order() {
        let [first, .., last] = BotScope::ALL;
        let one = toggled(&[], last, true);
        let both = toggled(&one, first, true);
        assert_eq!(both, [first, last]);
        assert_eq!(toggled(&both, first, true), both);
        assert_eq!(toggled(&both, last, false), [first]);
    }

    #[test]
    fn a_name_is_sent_only_when_it_changed() {
        assert_eq!(renamed(" Build bot ", "Build bot"), None);
        assert_eq!(renamed("Release bot", "Build bot").as_deref(), Some("Release bot"));
    }
}
