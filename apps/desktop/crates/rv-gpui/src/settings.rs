//! Settings and my profile, in categories: my account and status,
//! notifications, language, message actions, voice, encryption, security,
//! devices, bots and workflows (Vibez accounts), the accounts on this machine,
//! the app itself; the administration and signing out below.

mod account;
mod app;
mod devices;
mod native_bots;
mod native_profiles;
mod native_workflows;
pub mod voice;

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::*;
use rv_core::admin::Admin;
use rv_core::native::NativeSession;
use rv_core::provider::Chat;
use rv_core::session::{Session, SessionInfo};
use rv_core::whatsapp_session::WaSession;
use rv_desktop::i18n::{self, t};

use crate::chat::ChatPage;
use crate::form::{self, ChoiceRow, Group, Host, Sidebar, act};

const NOTIFICATION_CHOICES: [&str; 4] = ["default", "all", "mention", "nothing"];
const LANGUAGE_CHOICES: [&str; 3] = ["auto", "fr", "en"];

/// A category: its id, icon and title key. They show in this file's order,
/// each only when it has something for the account.
type Category = (&'static str, IconName, &'static str);
const ACCOUNT: Category = ("account", IconName::User, "settings.cat.account");
const NOTIFICATIONS: Category = ("notifications", IconName::Bell, "settings.cat.notifications");
const LANGUAGE: Category = ("language", IconName::Languages, "settings.cat.language");
const PERSONAL: Category = ("message-actions", IconName::Sparkles, "tr.title");
const VOICE: Category = ("voice", IconName::Mic, "settings.cat.voice");
const ENCRYPTION: Category = ("encryption", IconName::Lock, "settings.cat.encryption");
const SECURITY: Category = ("security", IconName::ShieldCheck, "settings.cat.security");
const DEVICES: Category = ("devices", IconName::Monitor, "settings.cat.devices");
const BOTS: Category = ("bots", IconName::Bot, "settings.cat.bots");
const WORKFLOWS: Category = ("workflows", IconName::Workflow, "settings.cat.workflows");
const ACCOUNTS: Category = ("accounts", IconName::Users, "settings.cat.accounts");
const APP: Category = ("app", IconName::Settings, "settings.cat.app");

fn add(
    dialog: &mut Sidebar,
    (id, icon, title): Category,
    build: impl FnOnce(&Host, &mut Window, &mut App) -> AnyView + 'static,
) {
    dialog.add(id, icon, t(title), build);
}

/// The settings of the account on screen.
pub fn open(chat: &mut ChatPage, window: &mut Window, cx: &mut Context<ChatPage>) {
    match chat.chat.clone() {
        Some(Chat::Legacy(session)) => legacy(session, window, cx),
        Some(Chat::Native(session)) => native(session, window, cx),
        Some(Chat::WhatsApp(session)) => whatsapp(session, window, cx),
        None => {}
    }
}

/// The dialog with, under the categories it will hold, the administration
/// (shown to an administrator) and `sign_out`.
fn dialog(admin: Option<&Admin>, sign_out: &'static str) -> Sidebar {
    let mut dialog = Sidebar::new(t("settings.title"));
    if let Some(admin) = admin.cloned() {
        dialog.footer("admin", IconName::Server, t("admin.title"), false, false, move |host, window, cx| {
            host.close(window, cx);
            crate::admin::open(admin.clone(), window, cx);
        });
    }
    dialog.footer("sign-out", IconName::LogOut, t(sign_out), true, true, |host, window, cx| {
        host.close(window, cx);
        if let Some(chat) = crate::window::chat(cx) {
            chat.update(cx, |chat, cx| chat.sign_out(cx));
        }
    });
    dialog
}

fn present(dialog: Sidebar, admin: Option<Admin>, window: &mut Window, cx: &mut App) {
    let host = dialog.present(None, window, cx);
    if let Some(admin) = admin {
        let shown = host.clone();
        host.work(
            async move { admin.is_admin().await },
            move |admin, _, cx| shown.show_footer("admin", admin, cx),
            window,
            cx,
        );
    }
}

fn legacy(session: Arc<Session>, window: &mut Window, cx: &mut App) {
    let admin = Admin::RocketChat(session.clone());
    let mut dialog = dialog(Some(&admin), "rooms.sign_out");
    // The account and the notifications show what one request says.
    let shared: Rc<std::cell::RefCell<Option<Entity<account::Account>>>> = Rc::default();
    let (made, s) = (shared.clone(), session.clone());
    add(&mut dialog, ACCOUNT, move |host, window, cx| {
        let account = cx.new(|cx| account::Account::new(host, s, window, cx));
        made.replace(Some(account.clone()));
        account.into()
    });
    add(&mut dialog, NOTIFICATIONS, move |_, _, cx| {
        let account = shared.borrow().clone();
        let notifier = app::notifier(cx);
        drawn(cx, move |_, cx| {
            form::page()
                .children(account.as_ref().map(|account| account.update(cx, |account, cx| account.notifications(cx))))
                .children(notifier.clone())
                .into_any_element()
        })
    });
    add(&mut dialog, LANGUAGE, |_, _, cx| app::language(cx));
    message_actions(&mut dialog, &session.info);
    calls(&mut dialog, None);
    if session.info.mattermost.is_none() && session.info.slack.is_none() && session.info.teams.is_none() {
        let s = session.clone();
        add(&mut dialog, ENCRYPTION, move |host, _, cx| account::encryption(host, s, cx));
    }
    machine(&mut dialog, &session.info);
    present(dialog, Some(admin), window, cx);
}

fn native(session: Arc<NativeSession>, window: &mut Window, cx: &mut App) {
    let admin = Admin::Native(session.clone());
    let mut dialog = dialog(Some(&admin), "rooms.sign_out");
    let supported = |feature: &str| session.supported_features().iter().any(|f| f == feature);
    let shared: Rc<std::cell::RefCell<Option<Entity<native_profiles::Profile>>>> = Rc::default();
    let (made, s) = (shared.clone(), session.clone());
    add(&mut dialog, ACCOUNT, move |host, window, cx| {
        let profile = cx.new(|cx| native_profiles::Profile::new(host, s, window, cx));
        made.replace(Some(profile.clone()));
        profile.into()
    });
    let has_notifier = app::notifier(cx).is_some();
    if session.profiles_available() || has_notifier {
        let shared = shared.clone();
        add(&mut dialog, NOTIFICATIONS, move |_, _, cx| {
            let profile = shared.borrow().clone();
            let notifier = app::notifier(cx);
            drawn(cx, move |_, cx| {
                form::page()
                    .children(profile.iter().flat_map(|p| p.update(cx, |profile, cx| profile.notifications(cx))))
                    .children(notifier.clone())
                    .into_any_element()
            })
        });
    }
    if session.profiles_available() {
        add(&mut dialog, LANGUAGE, move |_, _, cx| {
            let profile = shared.borrow().clone();
            drawn(cx, move |_, cx| {
                form::page()
                    .children(profile.as_ref().map(|p| p.update(cx, |profile, cx| profile.language(cx))))
                    .into_any_element()
            })
        });
    } else {
        add(&mut dialog, LANGUAGE, |_, _, cx| app::language(cx));
    }
    message_actions(&mut dialog, &session.info);
    calls(&mut dialog, Some(session.clone()));
    if session.crypto_settings_supported() {
        let s = session.clone();
        add(&mut dialog, ENCRYPTION, move |_, window, cx| crate::native_crypto::page(s, window, cx).into());
    }
    let security = session.security_supported();
    if security {
        let s = session.clone();
        add(&mut dialog, SECURITY, move |host, window, cx| crate::native_security::page(host, s, window, cx).into());
    }
    if supported("device_sessions") {
        let s = session.clone();
        add(&mut dialog, DEVICES, move |host, window, cx| devices::page(host, s, window, cx));
    }
    if supported("bots") {
        let s = session.clone();
        add(&mut dialog, BOTS, move |host, window, cx| native_bots::page(host, s, security, window, cx));
    }
    if session.workflows_supported() {
        let s = session.clone();
        add(&mut dialog, WORKFLOWS, move |host, window, cx| native_workflows::page(host, s, security, window, cx));
    }
    machine(&mut dialog, &session.info);
    present(dialog, Some(admin), window, cx);
}

/// A linked WhatsApp account has no server profile and no administration.
fn whatsapp(session: Arc<WaSession>, window: &mut Window, cx: &mut App) {
    let mut dialog = dialog(None, "wa.logout");
    if app::notifier(cx).is_some() {
        add(&mut dialog, NOTIFICATIONS, |_, _, cx| {
            let notifier = app::notifier(cx);
            drawn(cx, move |_, _| form::page().children(notifier.clone()).into_any_element())
        });
    }
    add(&mut dialog, LANGUAGE, |_, _, cx| app::language(cx));
    message_actions(&mut dialog, &session.info);
    calls(&mut dialog, None);
    machine(&mut dialog, &session.info);
    present(dialog, None, window, cx);
}

fn message_actions(dialog: &mut Sidebar, info: &SessionInfo) {
    let info = info.clone();
    add(dialog, PERSONAL, move |_, window, cx| crate::translation::settings(&info, window, cx));
}

/// The devices of a Vibez voice session, and the calls the sidecar carries for
/// every account.
fn calls(dialog: &mut Sidebar, session: Option<Arc<NativeSession>>) {
    if rv_core::voice::available() {
        add(dialog, VOICE, move |host, window, cx| voice::page(host, session, window, cx));
    }
}

fn machine(dialog: &mut Sidebar, info: &SessionInfo) {
    let info = info.clone();
    add(dialog, ACCOUNTS, move |host, window, cx| app::accounts(host, info, window, cx));
    add(dialog, APP, app::about);
}

type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Drawn(Draw);

impl Render for Drawn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.0)(window, cx)
    }
}

/// A page that keeps nothing of its own.
fn drawn(cx: &mut App, draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> AnyView {
    cx.new(|_| Drawn(Box::new(draw))).into()
}

fn position(choices: &[&str], value: &str) -> usize {
    choices.iter().position(|choice| *choice == value).unwrap_or(0)
}

fn host_of(base_url: &str) -> String {
    url::Url::parse(base_url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default()
}

/// Asks the platform of this machine for a picture: its bytes and MIME type,
/// off the main thread; None when it is no image.
async fn read_picture(path: std::path::PathBuf) -> Option<(Vec<u8>, &'static str)> {
    tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(path).ok()?;
        let format = image::guess_format(&bytes).ok()?;
        Some((bytes, format.to_mime_type()))
    })
    .await
    .ok()
    .flatten()
}
