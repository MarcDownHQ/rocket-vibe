//! A YouTube, Dailymotion or Vimeo video, in our page around the site's own
//! player (`rv_core::player`).

use gtk::gdk;
use gtk::prelude::*;
use rv_core::player::{self, Navigation};
use rv_desktop::web_helper::Event;
use webkit6::prelude::*;

use crate::page::{tell, view};

thread_local! {
    static SESSION: webkit6::NetworkSession = webkit6::NetworkSession::new_ephemeral();
}

/// Plays the video in `window`, in place of what it shows.
pub fn play(window: &gtk::Window, provider: &str, id: &str, title: &str) {
    let Some(html) = player::page(provider, id) else {
        tell(Event::Failed { reason: format!("no player for {provider}") });
        return window.close();
    };
    window.set_title(Some(if title.is_empty() { provider } else { title }));
    let web = window.child().and_downcast::<webkit6::WebView>().unwrap_or_else(|| {
        let web = player_view();
        window.set_default_size(854, 480);
        window.set_child(Some(&web));
        web
    });
    web.load_html(&html, Some(&format!("{}/", player::ORIGIN)));
    window.present();
}

fn player_view() -> webkit6::WebView {
    let policies = webkit6::WebsitePolicies::builder().autoplay(webkit6::AutoplayPolicy::Allow).build();
    let web = SESSION.with(|session| view(session, &policies));
    if let Some(settings) = WebViewExt::settings(&web) {
        settings.set_media_playback_requires_user_gesture(false);
    }
    web.set_background_color(&gdk::RGBA::BLACK);
    web.connect_enter_fullscreen(|_| true);
    web.connect_decide_policy(|_, decision, kind| {
        let Some(action) =
            decision.downcast_ref::<webkit6::NavigationPolicyDecision>().and_then(|d| d.navigation_action())
        else {
            return false;
        };
        let target = action.request().and_then(|r| r.uri()).map(|u| u.to_string()).unwrap_or_default();
        let go = match kind {
            webkit6::PolicyDecisionType::NewWindowAction => Navigation::Browser,
            _ => {
                let ours = target == "about:blank" || rv_core::call::same_origin(&target, player::ORIGIN);
                let clicked = action.navigation_type() == webkit6::NavigationType::LinkClicked;
                player::navigation(&target, ours, clicked)
            }
        };
        if go == Navigation::Allow {
            return false;
        }
        decision.ignore();
        if go == Navigation::Browser && rv_core::call::origin(&target).is_some() {
            tell(Event::Browse { url: target });
        }
        true
    });
    web
}
