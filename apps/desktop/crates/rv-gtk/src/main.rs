#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod actions_menu;
mod activity_view;
mod admin;
mod admin_emoji;
mod admin_invitations;
mod attach;
mod background;
mod badge;
mod call_chat;
mod call_window;
mod cards;
mod chat;
mod composer;
mod details;
mod discussions;
mod emoji_picker;
mod experimental_preview;
mod export;
mod focus;
mod fonts;
mod forward;
mod gallery;
mod gst_stream;
mod icon;
#[cfg(target_os = "linux")]
mod linux;
mod local_search;
mod login;
mod login_recovery;
#[cfg(target_os = "macos")]
mod macos;
mod markdown_view;
mod marked;
mod mcp_ui;
mod media;
mod message_list;
mod native_call;
mod native_crypto;
mod native_quote_cards;
mod native_security;
mod new_channel;
mod notes;
mod notifier;
mod player;
mod previews;
mod rail;
mod reactions;
mod reminders;
mod room_notifications;
mod rows;
mod scheduled;
mod settings;
mod sidebar_dialog;
mod sign_in_window;
mod sizer;
mod slack_window;
mod smoke;
mod social;
mod spotlight;
mod staged;
mod style;
mod switcher;
mod thread;
mod thread_inbox;
mod threads;
mod tile_grid;
mod totp_qr;
mod translation;
mod unlock;
mod updater;
mod video;
mod whatsapp_link;
mod widgets;
mod window;
#[cfg(windows)]
mod windows;
mod workflow_forms;

use adw::prelude::*;
use gtk::glib;
use rv_desktop::{
    APP_ID, bundle, config_dir, crashlog, i18n, install_credential_sink, logs, mcp, on_tokio, recorder, runtime,
    secrets, sounds, spell,
};

thread_local! {
    static WINDOW: std::cell::RefCell<Option<std::rc::Rc<window::AppWindow>>> = const { std::cell::RefCell::new(None) };
}

fn window_of(app: &adw::Application) -> std::rc::Rc<window::AppWindow> {
    if let Some(window) = WINDOW.with_borrow(Clone::clone) {
        window.window.present();
        return window;
    }
    smoke::install_early();
    let window = window::AppWindow::new(app);
    smoke::install(&window);
    if !background::start_hidden() {
        window.window.present();
    }
    window.start();
    WINDOW.with_borrow_mut(|w| *w = Some(window.clone()));
    window
}

/// Being single-instance goes through the D-Bus session bus, which Windows
/// lacks: GLib's attempt to start one there aborted the app.
fn application_flags() -> gtk::gio::ApplicationFlags {
    let flags = gtk::gio::ApplicationFlags::HANDLES_OPEN;
    if cfg!(windows) { flags | gtk::gio::ApplicationFlags::NON_UNIQUE } else { flags }
}

fn main() -> glib::ExitCode {
    #[cfg(target_os = "linux")]
    linux::webkit_renderer();
    rv_core::identify();
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--mcp")) {
        return mcp::run("rocket-vibe-gtk");
    }
    let profile = mcp::profile_lock().ok();
    if let Some(file) = &profile
        && matches!(file.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock))
    {
        eprintln!("Close the RocketVibe MCP session before opening this profile.");
        return glib::ExitCode::FAILURE;
    }
    crashlog::install();
    rv_core::voice::set_log(crashlog::dir().join("voice.log"));
    logs::install();
    #[cfg(target_os = "macos")]
    macos::bundle_environment();
    #[cfg(target_os = "macos")]
    rv_native::follow_renamed_bundle();
    #[cfg(windows)]
    rv_desktop::std_streams::open();
    #[cfg(windows)]
    windows::text_backend();
    // One instance, except on Windows: a `rocketvibe://` link clicked elsewhere reaches the running app.
    let app = adw::Application::builder().application_id(APP_ID).flags(application_flags()).build();
    i18n::init();
    spell::start();
    install_credential_sink();
    app.connect_startup(|app| {
        focus::install();
        if std::env::var("RV_MCP_UI").as_deref() == Ok("1") {
            mcp_ui::install(app);
        }
        #[cfg(windows)]
        if !smoke::ime_unpinned() {
            windows::input_method();
        }
        background::install(app);
        // Register the notification action during GApplication startup, before
        // activation: the OS can launch us directly with this target.
        let action = gtk::gio::SimpleAction::new("open-message", Some(&glib::VariantType::new("(ss)").expect("type")));
        let weak = app.downgrade();
        action.connect_activate(move |_, target| {
            if let (Some(app), Some((key, message))) =
                (weak.upgrade(), target.and_then(|v| v.get::<(String, String)>()))
            {
                window_of(&app).open_notification(key, message);
            }
        });
        app.add_action(&action);
        // Notification v2 passes [target, reply] through ActivateAction; GLib
        // 2.86 marshals those two values into this exact nested tuple.
        let reply = gtk::gio::SimpleAction::new(
            "reply-native-notification",
            Some(&glib::VariantType::new("((ss)s)").expect("type")),
        );
        let weak = app.downgrade();
        reply.connect_activate(move |_, target| {
            if let (Some(app), Some(((key, message), text))) =
                (weak.upgrade(), target.and_then(|v| v.get::<((String, String), String)>()))
            {
                window_of(&app).reply_notification(key, message, text);
            }
        });
        app.add_action(&reply);
        #[cfg(target_os = "linux")]
        if let Some(settings) = gtk::Settings::default()
            && let Some(layout) = settings.gtk_decoration_layout()
        {
            // Preserve the desktop's chosen window controls, omit the app icon.
            let clean = layout
                .split(':')
                .map(|side| {
                    side.split(',')
                        .filter(|item| !matches!(*item, "icon" | "menu" | "appmenu"))
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .collect::<Vec<_>>()
                .join(":");
            settings.set_gtk_decoration_layout(Some(&clean));
        }
        style::load();
        if let Some(display) = gtk::gdk::Display::default() {
            icon::register(&display);
        }
    });
    app.connect_activate(|app| {
        if notifier::custom_smoke(app) {
            return;
        }
        if smoke::gallery(app) || smoke::native_call(app) {
            return;
        }
        window_of(app);
    });
    app.connect_open(|app, files, _| {
        let window = window_of(app);
        for file in files {
            window.open_link(&file.uri());
        }
    });
    let mut args: Vec<String> = std::env::args().collect();
    if let Some(code) = smoke::autostart() {
        return code;
    }
    if !rv_native::claim_instance(&args) {
        return glib::ExitCode::SUCCESS;
    }
    #[cfg(windows)]
    rv_native::take_notification_flags(&mut args);
    background::take_flag(&mut args);
    let code = app.run_with_args(&args);
    rv_native::close_call_windows();
    updater::exec_if_relaunching();
    if smoke::failed() { glib::ExitCode::FAILURE } else { code }
}
