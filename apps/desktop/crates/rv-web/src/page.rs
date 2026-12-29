//! The window every page is shown in, the orders read from standard input and
//! the events written to standard output.

use std::io::{BufRead, Write};
use std::process::ExitCode;

use gtk::prelude::*;
use gtk::{gdk, glib};
use rv_desktop::web_helper::{self, Event, Order};
use webkit6::prelude::*;

pub fn tell(event: Event) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(web_helper::write(&event).as_bytes()).and_then(|()| out.flush());
}

/// A web view that keeps nothing on disk and is granted nothing.
pub fn view(session: &webkit6::NetworkSession, policies: &webkit6::WebsitePolicies) -> webkit6::WebView {
    let web = webkit6::WebView::builder().network_session(session).website_policies(policies).build();
    if let Some(settings) = WebViewExt::settings(&web) {
        settings.set_enable_developer_extras(false);
        settings.set_enable_webrtc(false);
        settings.set_enable_media_stream(false);
        if rv_desktop::media::video_on_cpu() {
            settings.set_hardware_acceleration_policy(webkit6::HardwareAccelerationPolicy::Never);
        }
    }
    web.connect_permission_request(|_, request| {
        request.deny();
        true
    });
    web.connect_load_changed(|web, event| {
        if event == webkit6::LoadEvent::Finished {
            tell(Event::Loaded { url: web.uri().unwrap_or_default().to_string() });
        }
    });
    web.set_hexpand(true);
    web.set_vexpand(true);
    web
}

/// F11 fills the screen; Escape leaves it, then closes the window.
fn keys(window: &gtk::Window) {
    let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        let Some(window) = weak.upgrade() else { return glib::Propagation::Proceed };
        match key {
            gdk::Key::F11 => window.set_fullscreened(!window.is_fullscreen()),
            gdk::Key::Escape if window.is_fullscreen() => window.unfullscreen(),
            gdk::Key::Escape => window.close(),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    window.add_controller(keys);
}

fn say(window: &gtk::Window, title: &str, text: &str) {
    let label = |text: &str| gtk::Label::builder().label(text).wrap(true).xalign(0.).build();
    let (heading, body) = (label(title), label(text));
    heading.add_css_class("title-2");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&heading);
    content.append(&body);
    for set in
        [gtk::Box::set_margin_top, gtk::Box::set_margin_bottom, gtk::Box::set_margin_start, gtk::Box::set_margin_end]
    {
        set(&content, 24);
    }
    window.set_title(Some("RocketVibe"));
    window.set_default_size(440, -1);
    window.set_child(Some(&content));
    window.present();
}

pub fn run() -> ExitCode {
    // The window belongs with the app's own.
    glib::set_prgname(Some(rv_desktop::APP_ID));
    if let Err(error) = gtk::init() {
        tell(Event::Failed { reason: error.to_string() });
        tell(Event::Closed);
        return ExitCode::FAILURE;
    }
    let window = gtk::Window::new();
    keys(&window);
    let end = glib::MainLoop::new(None, false);
    let closing = end.clone();
    window.connect_close_request(move |_| {
        closing.quit();
        glib::Propagation::Proceed
    });
    let (sender, orders) = async_channel::unbounded::<Order>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Some(order) = web_helper::read(&line)
                && sender.send_blocking(order).is_err()
            {
                break;
            }
        }
        // The app is gone, or let go of the page: dropping the sender ends the loop.
    });
    let ending = end.clone();
    glib::spawn_future_local(async move {
        while let Ok(order) = orders.recv().await {
            match order {
                Order::Play { provider, id, title } => crate::player::play(&window, &provider, &id, &title),
                Order::SignIn { page, url, title } => crate::sign_in::open(&window, page, &url, &title),
                Order::Say { title, text } => say(&window, &title, &text),
                Order::Close => break,
            }
        }
        window.destroy();
        ending.quit();
    });
    end.run();
    tell(Event::Closed);
    ExitCode::SUCCESS
}
