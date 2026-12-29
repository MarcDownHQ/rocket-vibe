//! A provider's sign-in: Infomaniak's for kChat, which ends on a redirect no
//! desktop browser would hand back, and Slack's, which ends on its web client
//! with the session in its cookies. The address that ends it is never loaded.

use std::cell::Cell;
use std::rc::Rc;

use gtk::gio;
use gtk::prelude::*;
use rv_core::mattermost::oauth;
use rv_core::slack::browser_login::{WINDOW_COOKIES, window_done, window_page};
use rv_desktop::web_helper::{Cookie, Event, Secret, SignInPage};
use webkit6::prelude::*;

use crate::page::{tell, view};

/// The addresses that stay in the window, the one that ends the sign-in, and
/// whose cookies to read then.
struct Site {
    inside: fn(&str) -> bool,
    done: fn(&str) -> bool,
    cookies: Option<&'static str>,
    size: (i32, i32),
}

fn site(page: SignInPage) -> Site {
    match page {
        SignInPage::Infomaniak => {
            Site { inside: oauth::is_sign_in_page, done: oauth::is_redirect, cookies: None, size: (520, 720) }
        }
        SignInPage::Slack => {
            Site { inside: window_page, done: window_done, cookies: Some(WINDOW_COOKIES), size: (560, 760) }
        }
    }
}

pub fn open(window: &gtk::Window, page: SignInPage, url: &str, title: &str) {
    let site = Rc::new(site(page));
    let session = webkit6::NetworkSession::new_ephemeral();
    let web = view(&session, &webkit6::WebsitePolicies::builder().build());
    let finish = {
        let (site, window, ended) = (site.clone(), window.downgrade(), Rc::new(Cell::new(false)));
        move |reached: String| {
            if !ended.replace(true) {
                end(&site, &session, reached, window.clone());
            }
        }
    };
    let failed = (finish.clone(), site.done);
    web.connect_decide_policy(move |web, decision, kind| {
        let Some(action) =
            decision.downcast_ref::<webkit6::NavigationPolicyDecision>().and_then(|d| d.navigation_action())
        else {
            return false;
        };
        let target = action.request().and_then(|r| r.uri()).map(|u| u.to_string()).unwrap_or_default();
        if (site.done)(&target) {
            decision.ignore();
            finish(target);
            return true;
        }
        // A frame created during a click inherits its user gesture.
        let clicked = action.is_user_gesture()
            && (action.navigation_type() == webkit6::NavigationType::LinkClicked
                || kind == webkit6::PolicyDecisionType::NewWindowAction);
        let ours = (site.inside)(&target);
        if kind == webkit6::PolicyDecisionType::NavigationAction && (target == "about:blank" || ours || !clicked) {
            return false;
        }
        decision.ignore();
        if kind == webkit6::PolicyDecisionType::NewWindowAction && ours {
            web.load_uri(&target);
        } else if clicked && (target.starts_with("https://") || target.starts_with("http://")) {
            tell(Event::Browse { url: target });
        }
        true
    });
    web.connect_load_failed(move |_, _, failing, _| {
        let (finish, done) = &failed;
        let ends = done(failing);
        if ends {
            finish(failing.to_owned());
        }
        ends
    });
    let (width, height) = self::site(page).size;
    window.set_title(Some(title));
    window.set_default_size(width, height);
    window.set_child(Some(&web));
    web.load_uri(url);
    window.present();
}

/// Tells the app where the sign-in ended, with the site's cookies, and closes the window.
fn end(site: &Site, session: &webkit6::NetworkSession, reached: String, window: gtk::glib::WeakRef<gtk::Window>) {
    let answer = move |cookies: Vec<Cookie>| {
        tell(Event::SignedIn { reached: Secret(reached), cookies });
        if let Some(window) = window.upgrade() {
            window.close();
        }
    };
    let Some((from, manager)) = site.cookies.zip(session.cookie_manager()) else { return answer(Vec::new()) };
    manager.cookies(from, None::<&gio::Cancellable>, move |found| {
        answer(found.unwrap_or_default().into_iter().filter_map(cookie).collect());
    });
}

fn cookie(mut found: webkit6::soup::Cookie) -> Option<Cookie> {
    Some(Cookie {
        name: found.name()?.to_string(),
        value: Secret(found.value()?.to_string()),
        domain: found.domain()?.to_string(),
        path: found.path().map_or_else(|| "/".to_owned(), |path| path.to_string()),
        secure: found.is_secure(),
        http_only: found.is_http_only(),
    })
}
