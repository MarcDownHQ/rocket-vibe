//! The settings of this machine: the language, who shows the notifications,
//! the accounts signed in here, startup and background, updates and logs.

use super::*;
use crate::form::{ButtonRow, Row, SwitchRow};
use crate::style::readable;
use crate::ui::{Tasks, icon_button, toast};
use crate::{background, notifier, updater};

struct Language {
    chosen: usize,
}

/// The app's language, saved for the next launch.
pub(super) fn language(cx: &mut App) -> AnyView {
    cx.new(|_| Language { chosen: position(&LANGUAGE_CHOICES, &i18n::saved_choice()) }).into()
}

pub(super) fn language_labels() -> impl Iterator<Item = &'static str> {
    LANGUAGE_CHOICES.iter().map(|choice| t(&format!("settings.lang_{choice}")))
}

impl Render for Language {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pick = cx.listener(|this, at: &usize, _, cx| {
            this.chosen = *at;
            i18n::save_choice(LANGUAGE_CHOICES[*at]);
            cx.notify();
        });
        form::page().child(
            Group::titled(t("settings.language")).child(
                ChoiceRow::new("language", t("settings.language"), language_labels(), self.chosen, pick)
                    .subtitle(t("settings.language_restart")),
            ),
        )
    }
}

/// Who shows the notifications, a test, and the system's own settings.
pub(super) struct NotifierGroup {
    shown_by: String,
    refused: bool,
}

pub(super) fn notifier(cx: &mut App) -> Option<Entity<NotifierGroup>> {
    let current = notifier::current(cx);
    if current.is_none() && notifier::system_settings_uri().is_none() {
        return None;
    }
    let group = cx.new(|_| NotifierGroup { shown_by: "…".into(), refused: false });
    if let Some(notifier) = current {
        describe(&group, &notifier, cx);
    }
    Some(group)
}

fn describe(group: &Entity<NotifierGroup>, notifier: &notifier::Notifier, cx: &mut App) {
    let weak = group.downgrade();
    notifier.describe(
        move |text, cx| {
            let _ = weak.update(cx, |group, cx| {
                group.shown_by = text;
                cx.notify();
            });
        },
        cx,
    );
}

impl NotifierGroup {
    /// Windows only: its own cards, or the system's toasts.
    fn style(&mut self, custom: bool, cx: &mut Context<Self>) {
        let Some(notifier) = notifier::current(cx).filter(|_| custom != notifier::custom_enabled()) else { return };
        self.refused = notifier.set_custom(custom, cx).is_err();
        cx.notify();
        if !self.refused {
            let this = cx.entity();
            cx.defer(move |cx| describe(&this, &notifier, cx));
        }
    }
}

impl Render for NotifierGroup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let test = |_: &mut Window, cx: &mut App| {
            if let Some(notifier) = notifier::current(cx) {
                notifier.test(cx);
            }
        };
        let mut group = Group::titled(t("settings.desktop_notifications"));
        if notifier::current(cx).is_some() {
            group = group.child(Row::new("shown-by", t("notify.shown_by")).subtitle(self.shown_by.clone()));
            if cfg!(windows) {
                let pick = cx.listener(|this, at: &usize, _, cx| this.style(*at == 1, cx));
                let hint = if self.refused { "settings.save_failed" } else { "notify.style_hint" };
                group = group.child(
                    ChoiceRow::new(
                        "style",
                        t("notify.style"),
                        [t("notify.style_system"), "RocketVibe"],
                        usize::from(notifier::custom_enabled()),
                        pick,
                    )
                    .subtitle(t(hint)),
                );
            }
            group = group.child(
                Row::new("test", t("notify.test"))
                    .subtitle(t("notify.test_hint"))
                    .suffix(crate::assets::icon(IconName::Bell).size(px(16.)))
                    .on_click(test),
            );
            if cfg!(windows) {
                let change = cx.listener(|_, on: &bool, _, cx| {
                    notifier::set_own_sound(*on);
                    cx.notify();
                });
                group = group.child(
                    SwitchRow::new("sound", t("notify.sound"), notifier::own_sound(), change)
                        .subtitle(t("notify.sound_hint")),
                );
            }
        }
        if let Some(uri) = notifier::system_settings_uri() {
            group = group.child(
                ButtonRow::new("system", t("notify.system_settings"), move |_, cx| crate::links::open_uri(uri, cx))
                    .end_icon(IconName::ExternalLink),
            );
        }
        group
    }
}

/// The accounts on this machine, and the server of this one.
struct Accounts {
    host: Host,
    info: SessionInfo,
    all: Vec<SessionInfo>,
}

pub(super) fn accounts(host: &Host, info: SessionInfo, window: &mut Window, cx: &mut App) -> AnyView {
    let host = host.clone();
    cx.new(|cx: &mut Context<Accounts>| {
        cx.work_in(window, rv_desktop::secrets::load_all(), |this, all, _, cx| {
            this.all = all;
            cx.notify();
        });
        Accounts { host, info, all: Vec::new() }
    })
    .into()
}

impl Render for Accounts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use rv_core::whatsapp::is_whatsapp;
        let current = rv_desktop::secrets::account_key(&self.info);
        let rows = self.all.iter().enumerate().map(|(at, info)| {
            let row = Row::new(("account", at), format!("@{}", info.username)).subtitle(if is_whatsapp(info) {
                "WhatsApp".to_owned()
            } else {
                host_of(&info.base_url)
            });
            if rv_desktop::secrets::account_key(info) == current {
                return row.suffix(div().text_color(rgb(crate::style::MUTED)).child(readable(t("settings.current"))));
            }
            let (host, info) = (self.host.clone(), info.clone());
            row.on_click(move |window, cx| {
                host.close(window, cx);
                let info = info.clone();
                crate::window::with(cx, |app, window, cx| app.switch_to(info, window, cx));
            })
        });
        let host = self.host.clone();
        let add = ButtonRow::new("add", t("settings.add_account"), move |window, cx| {
            host.close(window, cx);
            crate::window::with(cx, |app, window, cx| app.add_account(window, cx));
        })
        .start_icon(IconName::Plus);
        let hide = cx.listener(|_, hide: &bool, _, cx| {
            let hide = *hide;
            rv_desktop::server_rail::set_hidden(hide);
            crate::window::with(cx, move |app, _, cx| app.hide_rail(hide, cx));
            cx.notify();
        });
        form::page()
            .child(Group::titled(t("settings.accounts")).children(rows).child(add))
            .child(
                Group::new().child(
                    SwitchRow::new("hide-rail", t("settings.hide_rail"), rv_desktop::server_rail::hidden(), hide)
                        .subtitle(t("settings.hide_rail_hint")),
                ),
            )
            .children((!is_whatsapp(&self.info)).then(|| {
                Group::titled(t("settings.account"))
                    .child(Row::new("server", t("settings.server")).subtitle(self.info.base_url.clone()).selectable())
            }))
    }
}

/// Startup and background, then the version, updates and logs.
struct About {
    host: Host,
    checking: bool,
}

pub(super) fn about(host: &Host, _: &mut Window, cx: &mut App) -> AnyView {
    let host = host.clone();
    cx.new(|_| About { host, checking: false }).into()
}

impl About {
    fn check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.checking = true;
        cx.notify();
        cx.work_in(window, updater::check(), |this, found, window, cx| {
            this.checking = false;
            cx.notify();
            match found {
                Ok(Some(release)) => {
                    this.host.close(window, cx);
                    updater::present(release, cx);
                }
                Ok(None) => toast(t("settings.updates_none"), window, cx),
                Err(error) => {
                    eprintln!("Update check failed: {error}");
                    toast(t("settings.updates_failed"), window, cx);
                }
            }
        });
    }

    /// Closing the window without quitting, and starting at login.
    fn background(&self, cx: &mut Context<Self>) -> Group {
        let place = if cfg!(windows) { "settings.keep_running_tray" } else { "settings.keep_running_dock" };
        let keep = cx.listener(|_, on: &bool, _, cx| {
            background::set_keep_running(*on, cx);
            cx.notify();
        });
        let login = cx.listener(|_, on: &bool, window, cx| {
            if rv_native::autostart() != *on
                && let Err(error) = rv_native::set_autostart(*on)
            {
                eprintln!("Start at login not changed: {error}");
                toast(t("settings.start_at_login_failed"), window, cx);
            }
            cx.notify();
        });
        Group::titled(t("settings.background"))
            .child(
                SwitchRow::new("keep-running", t("settings.keep_running"), background::keep_running(), keep)
                    .subtitle(t(place)),
            )
            .child(
                SwitchRow::new("start-at-login", t("settings.start_at_login"), rv_native::autostart(), login)
                    .subtitle(t("settings.start_at_login_hint"))
                    .disabled(!rv_native::autostart_supported()),
            )
    }
}

impl Render for About {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let automatic = cx.listener(|_, on: &bool, _, cx| {
            updater::set_automatic(*on);
            cx.notify();
        });
        let logs = rv_desktop::crashlog::dir();
        let shown = logs.to_string_lossy().into_owned();
        form::page().children(background::SUPPORTED.then(|| self.background(cx))).child(
            Group::titled(t("settings.about"))
                .child(Row::new("version", t("settings.version")).subtitle(env!("CARGO_PKG_VERSION")).selectable())
                .child(
                    SwitchRow::new("updates", t("settings.updates_auto"), updater::automatic(), automatic)
                        .subtitle(t("settings.updates_auto_hint")),
                )
                .child(
                    ButtonRow::new("check", t("settings.updates_check"), act(cx, Self::check)).disabled(self.checking),
                )
                .child(
                    Row::new("logs", t("settings.logs")).subtitle(shown).selectable().suffix(
                        icon_button("open-logs", IconName::FolderOpen, t("settings.logs_open"))
                            .on_click(move |_, _, cx| cx.open_with_system(&logs)),
                    ),
                ),
        )
    }
}
