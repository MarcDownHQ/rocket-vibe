//! A provider's sign-in page in a window of its own: the `rocket-vibe-web`
//! helper on Linux, WebView2 or WKWebView through rv-native elsewhere. What
//! it hands back signs someone in and is never logged.

use gpui_kit::*;
use rv_core::slack::browser_login::{WINDOW_START, WindowCookie};
use rv_desktop::i18n::t;

/// Opens Infomaniak's sign-in at `url`. The redirect it ended on, None when
/// its window was closed first. Dropping the future closes the window on Linux.
pub async fn infomaniak(url: String, cx: &mut AsyncApp) -> Result<Option<String>, String> {
    let title = t("login.infomaniak");
    Ok(show(Site::Infomaniak, url, title, cx).await?.map(|(reached, _)| reached))
}

/// Opens Slack's sign-in: the page it ended on and the cookies it left.
pub async fn slack(cx: &mut AsyncApp) -> Result<Option<(String, Vec<WindowCookie>)>, String> {
    show(Site::Slack, WINDOW_START.to_owned(), t("slack.signIn"), cx).await
}

#[derive(Clone, Copy)]
enum Site {
    Infomaniak,
    Slack,
}

type End = Option<(String, Vec<WindowCookie>)>;

#[cfg(target_os = "linux")]
async fn show(site: Site, url: String, title: &str, cx: &mut AsyncApp) -> Result<End, String> {
    use rv_desktop::web_helper::{self, Event, Order, SignInPage};

    let page = match site {
        Site::Infomaniak => SignInPage::Infomaniak,
        Site::Slack => SignInPage::Slack,
    };
    let order = Order::SignIn { page, url, title: title.to_owned() };
    let (_window, mut events) = web_helper::start(order).ok_or("rocket-vibe-web is not installed")?;
    while let Some(event) = events.recv().await {
        match event {
            Event::SignedIn { reached, cookies } => {
                let cookies = cookies.into_iter().map(|cookie| WindowCookie {
                    name: cookie.name,
                    value: cookie.value.0.into(),
                    domain: cookie.domain,
                    path: cookie.path,
                    secure: cookie.secure,
                    http_only: cookie.http_only,
                });
                return Ok(Some((reached.0, cookies.collect())));
            }
            Event::Browse { url } => cx.update(|cx| crate::links::open_uri(&url, cx)),
            Event::Failed { reason } => return Err(reason),
            Event::Loaded { .. } => {}
            Event::Closed => break,
        }
    }
    Ok(None)
}

#[cfg(not(target_os = "linux"))]
async fn show(site: Site, url: String, title: &str, _: &mut AsyncApp) -> Result<End, String> {
    use rv_core::mattermost::oauth;
    use rv_core::slack::browser_login::{WINDOW_COOKIES, window_done, window_page};
    use std::rc::Rc;

    let (told, mut answer) = tokio::sync::mpsc::unbounded_channel();
    match site {
        Site::Infomaniak => {
            let caught = Rc::new(move |reached: String| {
                let _ = told.send((reached, Vec::new()));
            });
            let sign_in = rv_native::SignIn { page: oauth::is_sign_in_page, redirect: oauth::is_redirect, caught };
            rv_native::sign_in_window(&url, title, sign_in)?;
        }
        Site::Slack => {
            let caught = Rc::new(move |reached: String, cookies: Vec<rv_native::Cookie>| {
                let cookies = cookies.into_iter().map(|cookie| WindowCookie {
                    name: cookie.name,
                    value: cookie.value.into(),
                    domain: cookie.domain,
                    path: cookie.path,
                    secure: cookie.secure,
                    http_only: cookie.http_only,
                });
                let _ = told.send((reached, cookies.collect()));
            });
            let sign_in =
                rv_native::SessionSignIn { page: window_page, done: window_done, cookie_url: WINDOW_COOKIES, caught };
            rv_native::session_sign_in_window(&url, title, sign_in)?;
        }
    }
    Ok(answer.recv().await)
}
