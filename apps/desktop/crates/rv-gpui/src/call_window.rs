//! Calls open in a window of their own, not in a browser tab: WebView2 on
//! Windows and WKWebView on macOS, through rv-native, locked on the call's
//! origin. On Linux the call opens as an app window of a Chromium browser when
//! one is installed. Otherwise the browser takes the call and a toast says why.

use std::rc::Rc;

use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
#[cfg(target_os = "linux")]
use rv_desktop::call_browser;
use rv_desktop::i18n::{t, tf};

use crate::links;
use crate::style::{self, Sans, fs, readable};
use crate::title_bar::{self, titled};
use crate::ui::{Act, Then, framed};

#[cfg(target_os = "linux")]
fn open_page(url: &str, _room: &str) -> Result<(), String> {
    call_browser::open(url)
}

#[cfg(not(target_os = "linux"))]
fn open_page(url: &str, room: &str) -> Result<(), String> {
    rv_native::call_window(url, &tf("call.window_title", &[("room", room)]), rv_core::call::allowed)
}

/// The call at `url`, in its own window; false when it went to the browser instead.
pub fn open(url: &str, room: &str, cx: &mut App) -> bool {
    let opened = open_page(url, room);
    if let Err(error) = &opened {
        eprintln!("Call window not opened: {error}");
        links::open_uri(url, cx);
    }
    opened.is_ok()
}

/// A Slack huddle in a call window already signed in with the session's
/// cookie; false when it went to the browser instead.
#[cfg(not(target_os = "linux"))]
pub fn open_slack(url: &str, room: &str, cookie: &str, cx: &mut App) -> bool {
    let title = tf("call.window_title", &[("room", room)]);
    let cookie = rv_native::Cookie {
        name: "d".to_owned(),
        value: cookie.to_owned(),
        domain: ".slack.com".to_owned(),
        path: "/".to_owned(),
        secure: true,
        http_only: true,
    };
    let opened = rv_native::call_window_with(url, &title, rv_core::slack::translate::huddle_allowed, vec![cookie]);
    if let Err(error) = &opened {
        eprintln!("Huddle window not opened: {error}");
        links::open_uri(url, cx);
    }
    opened.is_ok()
}

/// A meeting this account must end: `finish` runs once its window closed. In
/// the browser nothing tells that, so a small window stays to hang up from.
pub fn open_meeting(url: &str, room: &str, finish: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    #[cfg(target_os = "linux")]
    if let Some((mut child, profile)) = call_browser::meeting(url) {
        cx.spawn(async move |cx| {
            cx.background_spawn(async move {
                let _ = child.wait();
                let _ = std::fs::remove_dir_all(profile);
            })
            .await;
            cx.update(finish);
        })
        .detach();
        return;
    }
    let title = tf("call.window_title", &[("room", room)]);
    #[cfg(any(windows, target_os = "macos"))]
    if rv_native::call_window(url, &title, rv_core::call::allowed).is_ok() {
        let url = url.to_owned();
        cx.spawn(async move |cx| {
            while cx.update(|_| rv_native::call_open(&url)) {
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            }
            cx.update(finish);
        })
        .detach();
        return;
    }
    let bounds = Bounds::centered(None, size(px(340.), px(170.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: title_bar::options(title.clone()),
        app_owns_titlebar_drag: title_bar::OWNS_DRAG,
        app_id: Some(rv_desktop::APP_ID.to_owned()),
        ..Default::default()
    };
    let name = title.into();
    gpui_kit::open_window(options, cx, |window, cx| {
        let view = cx.new(|_| HangUp(name, Some(Box::new(finish))));
        let closing = view.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = closing.update(cx, |view, cx| view.finish(cx));
            true
        });
        view
    })
    .detach();
    links::open_uri(url, cx);
}

/// What ends a meeting the browser carries.
struct HangUp(SharedString, Option<Then>);

impl HangUp {
    fn finish(&mut self, cx: &mut Context<Self>) {
        if let Some(finish) = self.1.take() {
            cx.defer(finish);
        }
    }
}

impl Render for HangUp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        let leave = move |_: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |view, cx| view.finish(cx));
            true
        };
        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(12.))
            .p(px(16.))
            .bg(rgb(style::WINDOW))
            .text_color(rgb(style::TITLE))
            .sans()
            .text_size(fs(14.))
            .child(readable(t("call.browser_hang_up")))
            .child(div().flex().justify_center().child(
                Button::new("hang-up").danger().label(t("call.hang_up")).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.finish(cx);
                        window.remove_window();
                    },
                )),
            ));
        titled(self.0.clone(), leave, content, window)
    }
}

/// A dialog with Close and other answers; Enter gives the one marked first.
fn choices(
    title: &'static str,
    body: &'static str,
    link: Option<String>,
    answers: Vec<(&'static str, &'static str, bool, Act)>,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog, window, _| {
        let first = answers.iter().find(|(_, _, first, _)| *first).map(|(_, _, _, run)| run.clone());
        framed(dialog, t(title), 440., window)
            .on_ok(move |_, window, cx| {
                first.iter().for_each(|run| run(window, cx));
                true
            })
            .child(div().text_size(fs(14.)).text_color(rgb(style::MUTED)).child(readable(t(body))))
            .children(link.clone().map(|link| Label::new(link).selectable(true).text_size(fs(14.))))
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("close").label(t("call.close")).on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .children(answers.iter().map(|(id, label, first, run)| {
                        let run = run.clone();
                        Button::new(*id).label(t(label)).when(*first, |b| b.primary()).on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            run(window, cx);
                        })
                    })),
            )
    });
}

/// A Teams call the app cannot carry itself: said so, with Teams in the browser
/// to open it there. No page of Teams opens in a window of the app, which could
/// not sign it in.
pub fn teams_elsewhere(url: &str, window: &mut Window, cx: &mut App) {
    let url = url.to_owned();
    let open: Act = Rc::new(move |_, cx| links::open_uri(&url, cx));
    let answers = vec![("open", "call.open_teams", true, open)];
    choices("call.teams_elsewhere_title", "call.teams_elsewhere", None, answers, window, cx);
}

/// The meeting's link, to copy or open in the browser, like the official client's info button.
pub fn info(link: &str, window: &mut Window, cx: &mut App) {
    let (copied, target) = (link.to_owned(), link.to_owned());
    let copy: Act = Rc::new(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone())));
    let open: Act = Rc::new(move |_, cx| links::open_uri(&target, cx));
    let answers = vec![("copy", "call.copy_link", true, copy), ("open", "call.open_browser", false, open)];
    choices("call.info", "call.link", Some(link.to_owned()), answers, window, cx);
}
