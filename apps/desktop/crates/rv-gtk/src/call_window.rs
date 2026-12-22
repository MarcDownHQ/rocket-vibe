//! Calls open in a window of their own, not in a browser tab: WebView2 on
//! Windows and WKWebView on macOS, through rv-native, locked on the call's
//! origin. Linux distributions build WebKitGTK without WebRTC, which the
//! meeting needs, so there the call opens as an app window of a Chromium
//! browser when one is installed. Otherwise the browser takes the call and a
//! toast says why.

use adw::prelude::*;

use crate::i18n::t;

#[cfg(target_os = "linux")]
const APP_MODE_BROWSERS: [&str; 9] = [
    "chromium",
    "chromium-browser",
    "google-chrome",
    "google-chrome-stable",
    "brave",
    "brave-browser",
    "microsoft-edge",
    "microsoft-edge-stable",
    "vivaldi",
];

#[cfg(target_os = "linux")]
fn open_window(url: &str, _room: &str, fallback: impl Fn() + 'static) {
    open_in_profile(url, "call-window", fallback);
}

/// The call in an app window of a Chromium browser on the profile `name`,
/// kept under the app's data folder across calls.
#[cfg(target_os = "linux")]
fn open_in_profile(url: &str, name: &str, fallback: impl Fn() + 'static) {
    use gtk::glib;
    let Some(browser) = APP_MODE_BROWSERS.iter().find_map(glib::find_program_in_path) else {
        return fallback();
    };
    name_window(&browser, url);
    let profile = glib::user_data_dir().join("rocket-vibe-rs").join(name);
    let spawned = std::process::Command::new(&browser)
        .arg(format!("--app={url}"))
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--class=rocket-vibe-call")
        .args(["--no-first-run", "--no-default-browser-check"])
        .spawn();
    match spawned {
        Ok(mut child) => {
            eprintln!("Call in an app window of {}", browser.display());
            std::thread::spawn(move || child.wait());
        }
        Err(e) => {
            eprintln!("Call window not started: {e}");
            fallback();
        }
    }
}

/// Names the app window `browser` opened on `url` after the app, as a call window's.
pub fn name_app_window(browser: &std::path::Path, url: &str) {
    #[cfg(target_os = "linux")]
    name_window(browser, url);
    #[cfg(not(target_os = "linux"))]
    let _ = (browser, url);
}

/// What a call window entry carries, to find the ones left by earlier calls.
#[cfg(target_os = "linux")]
const CALL_ENTRY_MARK: &str = "X-RocketVibe-Call=true";

/// The desktop names a window's icon after a desktop entry with its app id.
/// The browser's window has none (on Wayland it ignores `--class` and takes
/// an id from the call's address), so the session showed a generic icon: a
/// hidden entry with our icon is written for it, and one for X11's class.
#[cfg(target_os = "linux")]
fn name_window(browser: &std::path::Path, url: &str) {
    use gtk::glib;
    let name = browser.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let prefix = match name.as_str() {
        n if n.starts_with("brave") => "brave",
        n if n.starts_with("microsoft-edge") => "msedge",
        n if n.starts_with("vivaldi") => "vivaldi",
        _ => "chrome",
    };
    let Some(wayland_id) = rv_core::call::app_window_id(prefix, url) else { return };
    let icon =
        glib::user_cache_dir().join("rocket-vibe-rs/icons/hicolor/256x256/apps").join(format!("{}.png", crate::APP_ID));
    let dir = glib::user_data_dir().join("applications");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let current = [format!("{wayland_id}.desktop"), "rocket-vibe-call.desktop".to_owned()];
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let stale = !current.iter().any(|c| entry.file_name().to_string_lossy() == c.as_str());
            if stale && std::fs::read_to_string(entry.path()).is_ok_and(|text| text.contains(CALL_ENTRY_MARK)) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    for (file, class) in [(&current[0], wayland_id.as_str()), (&current[1], "rocket-vibe-call")] {
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=rocket-vibe\nIcon={}\nExec=true\nNoDisplay=true\nStartupWMClass={class}\n{CALL_ENTRY_MARK}\n",
            icon.display()
        );
        let _ = std::fs::write(dir.join(file), entry);
    }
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
    if let Some((mut child, profile)) = meeting_browser(url) {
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

#[cfg(target_os = "linux")]
fn meeting_browser(url: &str) -> Option<(std::process::Child, std::path::PathBuf)> {
    use gtk::glib;
    use std::os::unix::fs::DirBuilderExt;
    let browser = APP_MODE_BROWSERS.iter().find_map(glib::find_program_in_path)?;
    let dir = glib::user_cache_dir().join(format!("rv-kmeet-{}", glib::uuid_string_random()));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
    name_window(&browser, url);
    match std::process::Command::new(browser)
        .arg(format!("--app={url}"))
        .arg(format!("--user-data-dir={}", dir.display()))
        .args(["--class=rocket-vibe-call", "--no-first-run", "--no-default-browser-check", "--disable-background-mode"])
        .spawn()
    {
        Ok(child) => Some((child, dir)),
        Err(_) => {
            let _ = std::fs::remove_dir(&dir);
            None
        }
    }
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
