//! The desktop app, drawn with GPUI.

#![allow(dead_code)]

mod actions_menu;
mod activity_view;
mod admin;
mod assets;
mod attach;
mod avatars;
mod background;
mod badge;
mod call_chat;
mod call_full;
mod call_parts;
mod call_window;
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
mod completion;
mod composer;
mod composer_quotes;
mod composer_view;
mod details;
mod discussions;
mod emoji_picker;
mod export;
mod format;
mod forward;
mod frames;
mod gallery;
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
mod ui;
mod unlock;
mod updater;
mod voice_menu;
mod whatsapp_link;
mod widgets;
mod window;
mod window_links;
mod window_notify;
mod window_rings;

use gpui_kit::*;
use rv_desktop::i18n;

use crate::window::AppWindow;

fn main() {
    rv_core::identify();
    rv_desktop::crashlog::install();
    rv_core::voice::set_log(rv_desktop::crashlog::dir().join("voice.log"));
    rv_desktop::logs::install();
    i18n::init();
    rv_desktop::spell::start();
    rv_desktop::install_credential_sink();
    gpui_kit::application().with_assets(assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        style::load(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        open_window(cx);
        cx.activate(true);
    });
}

fn open_window(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(360.), px(240.))),
        titlebar: Some(TitlebarOptions { title: Some("RocketVibe".into()), ..Default::default() }),
        app_id: Some(rv_desktop::APP_ID.to_owned()),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, |window, cx| {
        let app = cx.new(|cx| AppWindow::new(window, cx));
        keys::install(app.downgrade(), window.window_handle(), cx);
        let closing = app.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            closing.update(cx, |app, cx| app.close(window, cx)).unwrap_or(true)
        });
        app.update(cx, |app, cx| app.start(window, cx));
        app
    })
    .detach();
}
