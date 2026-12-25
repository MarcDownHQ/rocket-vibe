//! The desktop app, drawn with GPUI.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions_menu;
mod activity_view;
mod admin;
mod admin_emoji;
mod admin_invitations;
mod assets;
mod attach;
mod avatars;
mod background;
mod badge;
mod call_chat;
mod call_full;
mod call_parts;
mod call_window;
mod card_actions;
mod cards;
mod chat;
mod chat_calls;
mod chat_crypto;
mod chat_native;
mod chat_quotes;
mod chat_rooms;
mod chat_rows;
mod chat_thread;
mod chat_view;
mod chat_voice;
mod chat_whatsapp;
mod clipboard;
mod completion;
mod composer;
mod composer_quotes;
mod composer_view;
mod controls;
mod details;
mod discussions;
mod emoji_picker;
mod export;
mod files;
mod form;
mod format;
mod forward;
mod frames;
mod gallery;
mod gst_stream;
mod instance;
mod kept;
mod keys;
mod links;
mod local_search;
mod login;
mod markdown_view;
mod marked;
mod media;
mod mentions;
mod message_list;
mod native_call;
mod native_conversation;
mod native_crypto;
mod native_form;
mod native_menu;
mod native_quote_cards;
mod native_security;
mod new_channel;
mod notes;
mod notifier;
mod panels;
mod pictures;
mod player;
mod previews;
#[cfg(target_os = "linux")]
mod primary;
mod rail;
mod reactions;
mod reminders;
mod rich;
mod room_notifications;
mod room_picker;
mod room_row;
mod rows;
mod scheduled;
mod selection;
mod settings;
mod sidebar;
mod smoke;
mod social;
mod social_card;
mod spotlight;
mod staged;
mod style;
mod switcher;
mod thread;
mod thread_inbox;
mod threads;
mod tile_grid;
mod title_bar;
mod totp_qr;
mod translation;
mod translation_settings;
mod ui;
mod unlock;
mod updater;
mod video;
mod viewer;
mod voice_menu;
mod web_sign_in;
mod whatsapp_link;
mod widgets;
mod window;
mod window_links;
mod window_notify;
mod window_rings;
mod workflow_forms;

use std::process::{ExitCode, Termination};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::*;
use rv_desktop::{crashlog, i18n, logs, mcp};
use tokio::sync::mpsc::unbounded_channel;

use crate::instance::Request;
use crate::window::AppWindow;

/// GApplication's switch for a start on behalf of a request to come.
const SERVICE_FLAG: &str = "--gapplication-service";
const SERVICE_WAIT: Duration = Duration::from_secs(10);

fn main() -> ExitCode {
    #[cfg(target_os = "macos")]
    rv_desktop::bundle::gstreamer();
    rv_core::identify();
    let mut args: Vec<String> = std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()).collect();
    if args.get(1).is_some_and(|arg| arg == "--mcp") {
        return mcp::run("rocket-vibe-gpui").report();
    }
    let profile = mcp::profile_lock().ok();
    if let Some(file) = &profile
        && matches!(file.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock))
    {
        eprintln!("Close the RocketVibe MCP session before opening this profile.");
        return ExitCode::FAILURE;
    }
    crashlog::install();
    rv_core::voice::set_log(crashlog::dir().join("voice.log"));
    logs::install();
    logs::install_rust();
    #[cfg(target_os = "macos")]
    rv_native::follow_renamed_bundle();
    #[cfg(windows)]
    rv_desktop::std_streams::open();
    i18n::init();
    rv_desktop::spell::start();
    rv_desktop::install_credential_sink();
    if let Some(code) = smoke::autostart() {
        return code;
    }
    if !rv_native::claim_instance(&args) {
        return ExitCode::SUCCESS;
    }
    #[cfg(windows)]
    rv_native::take_notification_flags(&mut args);
    background::take_flag(&mut args);
    let service = args.iter().any(|arg| arg == SERVICE_FLAG);
    let links = instance::links(&args);
    let (sender, requests) = unbounded_channel();
    #[cfg(target_os = "linux")]
    if !instance::bus::claim(&links, service, &sender) {
        return ExitCode::SUCCESS;
    }
    let app = gpui_kit::application().with_assets(assets::Assets);
    #[cfg(target_os = "macos")]
    {
        let opened = sender.clone();
        app.on_open_urls(move |links| {
            let _ = opened.send(Request::Open(links));
        });
        app.on_reopen(|cx| instance::answer(Request::Show, cx));
    }
    app.run(move |cx| {
        gpui_kit::init(cx);
        gpui_kit::component::set_locale(if i18n::current() == i18n::Lang::Fr { "fr" } else { "en" });
        style::load(cx);
        cx.set_quit_mode(QuitMode::Explicit);
        // GPUI ends the process itself on macOS.
        #[cfg(target_os = "macos")]
        cx.on_app_quit(|_| async { updater::exec_if_relaunching() }).detach();
        background::install(sender, cx);
        instance::listen(requests, cx);
        if notifier::cards_smoke(cx) || smoke::gallery::start(cx) {
            return;
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        if service {
            return quit_unless_wanted(cx);
        }
        instance::answer(if links.is_empty() { Request::Show } else { Request::Open(links) }, cx);
    });
    rv_native::close_call_windows();
    updater::exec_if_relaunching();
    if FAILED.load(Ordering::SeqCst) || smoke::failed() { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn quit_unless_wanted(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SERVICE_WAIT).await;
        cx.update(|cx| {
            if !instance::wanted(cx) {
                cx.quit();
            }
        });
    })
    .detach();
}

static FAILED: AtomicBool = AtomicBool::new(false);

/// Opens the app's window, which then answers what waits for it.
fn open_window(cx: &mut App) {
    let shown = !background::start_hidden();
    let bounds = Bounds::centered(None, smoke::size().unwrap_or(size(px(1180.), px(760.))), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(360.), px(240.))),
        titlebar: title_bar::options("RocketVibe"),
        app_owns_titlebar_drag: title_bar::OWNS_DRAG,
        app_id: Some(rv_desktop::APP_ID.to_owned()),
        icon: Some(assets::app_icon()),
        show: shown,
        focus: shown,
        // A video keeps its rate while another window has the focus.
        inactive_frame_interval: None,
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        #[cfg(windows)]
        rv_native::set_window(background::handle(window));
        let app = cx.new(|cx| AppWindow::new(window, cx));
        keys::install(app.downgrade(), window.window_handle(), cx);
        let closing = app.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            closing.update(cx, |app, cx| app.close(window, cx)).unwrap_or(true)
        });
        smoke::install(&app, window, cx);
        app.update(cx, |app, cx| {
            app.start(window, cx);
            for request in instance::waiting(cx) {
                if shown || request != Request::Show {
                    app.answer(request, window, cx);
                }
            }
        });
        if shown {
            cx.activate(true);
        }
        app
    });
    leave_without(opened, cx);
}

/// With no window to show, staying would only keep the next launch from
/// starting. WebKitGTK's helper can still say why: GTK draws without a driver.
fn leave_without<T: 'static>(window: Task<Result<T>>, cx: &mut App) {
    cx.spawn(async move |cx| {
        if let Err(error) = window.await {
            eprintln!("The window could not be opened: {error:#}");
            #[cfg(target_os = "linux")]
            if !rv_desktop::updater::relaunch_with_system_drivers() {
                use rv_desktop::web_helper::{self, Event, Order};
                let (title, text) = (i18n::t("start.no_graphics").into(), i18n::t("start.no_graphics_hint").into());
                if let Some((_helper, mut events)) = web_helper::start(Order::Say { title, text }) {
                    while events.recv().await.is_some_and(|event| event != Event::Closed) {}
                }
            }
            FAILED.store(true, Ordering::SeqCst);
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}
