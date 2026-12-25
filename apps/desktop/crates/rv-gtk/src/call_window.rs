//! Calls open in a window of their own, not in a browser tab: WebView2 on
//! Windows and WKWebView on macOS, through rv-native, locked on the call's
//! origin. Linux distributions build WebKitGTK without WebRTC, which the
//! meeting needs, so there the call opens as an app window of a Chromium
//! browser when one is installed. Otherwise the browser takes the call and a
//! toast says why.

use adw::prelude::*;
#[cfg(target_os = "linux")]
use rv_desktop::call_browser;

use crate::i18n::t;

#[cfg(target_os = "linux")]
fn open_window(url: &str, _room: &str, fallback: impl Fn() + 'static) {
    if let Err(e) = call_browser::open(url) {
        eprintln!("Call window not started: {e}");
        fallback();
    }
}

/// Names the app window `browser` opened on `url` after the app, as a call window's.
pub fn name_app_window(browser: &std::path::Path, url: &str) {
    #[cfg(target_os = "linux")]
    call_browser::name_window(browser, url);
    #[cfg(not(target_os = "linux"))]
    let _ = (browser, url);
}

#[cfg(not(target_os = "linux"))]
fn open_window(url: &str, room: &str, fallback: impl Fn() + 'static) {
    let title = crate::i18n::tf("call.window_title", &[("room", room)]);
    if let Err(e) = rv_native::call_window(url, &title, rv_core::call::allowed) {
        eprintln!("Call window not opened: {e}");
        fallback();
    }
}

/// A Slack huddle in a call window already signed in with the session's
/// cookie, like a kMeet call; the browser when the window cannot open.
#[cfg(not(target_os = "linux"))]
pub fn open_slack(
    widget: &impl IsA<gtk::Widget>,
    url: &str,
    room: &str,
    cookie: zeroize::Zeroizing<String>,
    toast: impl Fn(String) + 'static,
) {
    let title = crate::i18n::tf("call.window_title", &[("room", room)]);
    let cookie = rv_native::Cookie {
        name: "d".to_owned(),
        value: cookie.to_string(),
        domain: ".slack.com".to_owned(),
        path: "/".to_owned(),
        secure: true,
        http_only: true,
    };
    if let Err(e) = rv_native::call_window_with(url, &title, rv_core::slack::translate::huddle_allowed, vec![cookie]) {
        eprintln!("Huddle window not opened: {e}");
        crate::cards::open_uri(widget, url);
        toast(t("call.in_browser").to_owned());
    }
}

/// A Teams call the app cannot carry itself: said so, with Teams in the browser
/// to open it there. No page of Teams opens in a window of the app, which could
/// not sign it in.
pub fn teams_elsewhere(widget: &impl IsA<gtk::Widget>, url: &str) {
    let dialog =
        adw::AlertDialog::builder().heading(t("call.teams_elsewhere_title")).body(t("call.teams_elsewhere")).build();
    dialog.add_responses(&[("close", t("call.close")), ("open", t("call.open_teams"))]);
    dialog.set_response_appearance("open", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("open"));
    dialog.set_close_response("close");
    let (anchor, url) = (widget.clone().upcast::<gtk::Widget>(), url.to_owned());
    dialog.connect_response(Some("open"), move |_, _| crate::cards::open_uri(&anchor, &url));
    crate::widgets::present(&dialog, Some(widget));
}

/// The call at `url`, in its own window; `toast` says so when it goes to the browser instead.
pub fn open(widget: &impl IsA<gtk::Widget>, url: &str, room: &str, toast: impl Fn(String) + 'static) {
    let (anchor, target) = (widget.clone().upcast::<gtk::Widget>(), url.to_owned());
    open_window(url, room, move || {
        crate::cards::open_uri(&anchor, &target);
        toast(t("call.in_browser").to_owned());
    });
}

pub fn open_meeting(widget: &impl IsA<gtk::Widget>, url: &str, room: &str, finish: impl FnOnce() + 'static) {
    use gtk::glib;
    let title = crate::i18n::tf("call.window_title", &[("room", room)]);
    #[cfg(target_os = "linux")]
    if let Some((mut child, profile)) = call_browser::meeting(url) {
        glib::spawn_future_local(async move {
            let _ = crate::on_tokio(async move {
                tokio::task::spawn_blocking(move || {
                    let _ = child.wait();
                    let _ = std::fs::remove_dir_all(profile);
                })
                .await
            })
            .await;
            finish();
        });
        return;
    }
    #[cfg(any(windows, target_os = "macos"))]
    if rv_native::call_window(url, &title, rv_core::call::allowed).is_ok() {
        let url = url.to_owned();
        glib::spawn_future_local(async move {
            while rv_native::call_open(&url) {
                glib::timeout_future(std::time::Duration::from_secs(1)).await;
            }
            finish();
        });
        return;
    }
    let control = adw::Window::builder().title(&title).default_width(340).build();
    crate::style::watch_window(&control);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.append(&adw::HeaderBar::new());
    column.append(
        &gtk::Label::builder().label(t("call.browser_hang_up")).wrap(true).margin_start(16).margin_end(16).build(),
    );
    let button = gtk::Button::builder()
        .label(t("call.hang_up"))
        .css_classes(["destructive-action", "pill"])
        .halign(gtk::Align::Center)
        .margin_bottom(16)
        .build();
    let weak = control.downgrade();
    button.connect_clicked(move |_| {
        if let Some(control) = weak.upgrade() {
            control.close();
        }
    });
    column.append(&button);
    control.set_content(Some(&column));
    let finish = std::cell::RefCell::new(Some(finish));
    control.connect_close_request(move |_| {
        if let Some(finish) = finish.take() {
            finish();
        }
        glib::Propagation::Proceed
    });
    control.present();
    crate::cards::open_uri(widget, url);
}

/// The meeting's link, to copy or open in the browser, like the official client's info button.
pub fn info(widget: &impl IsA<gtk::Widget>, link: &str) {
    let dialog = adw::AlertDialog::builder().heading(t("call.info")).body(t("call.link")).build();
    let label = gtk::Label::builder().label(link).selectable(true).wrap(true).css_classes(["call-link"]).build();
    dialog.set_extra_child(Some(&label));
    dialog.add_responses(&[
        ("close", t("call.close")),
        ("copy", t("call.copy_link")),
        ("open", t("call.open_browser")),
    ]);
    dialog.set_default_response(Some("copy"));
    dialog.set_close_response("close");
    let (anchor, link) = (widget.clone().upcast::<gtk::Widget>(), link.to_owned());
    dialog.connect_response(None, move |_, response| match response {
        "copy" => {
            if let Some(display) = gtk::gdk::Display::default() {
                display.clipboard().set_text(&link);
            }
        }
        "open" => crate::cards::open_uri(&anchor, &link),
        _ => {}
    });
    crate::widgets::present(&dialog, Some(widget));
}
