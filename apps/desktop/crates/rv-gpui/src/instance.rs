//! One app per session. A later launch, a `rocketvibe://` link and a click on
//! a notification of an earlier run all reach the running app as a `Request`:
//! over D-Bus on Linux, through rv-native on Windows, from the system on macOS.

#[cfg(target_os = "linux")]
pub mod bus;

use gpui_kit::*;
use tokio::sync::mpsc::UnboundedReceiver;
pub use tokio::sync::mpsc::UnboundedSender as Sender;

use crate::background;
use crate::window::{self, AppWindow};

// Notifications answer through D-Bus on Linux only.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Show,
    /// `rocketvibe://` links.
    Open(Vec<String>),
    /// A notification clicked, by the key it was shown under.
    Message {
        key: String,
        message: String,
    },
    Reply {
        key: String,
        message: String,
        text: String,
    },
    Quit,
}

/// What came before the window was there to answer it.
#[derive(Default)]
struct Waiting {
    opening: bool,
    requests: Vec<Request>,
}

impl Global for Waiting {}

pub fn listen(mut requests: UnboundedReceiver<Request>, cx: &mut App) {
    cx.spawn(async move |cx| {
        while let Some(request) = requests.recv().await {
            cx.update(|cx| answer(request, cx));
        }
    })
    .detach();
}

pub fn answer(request: Request, cx: &mut App) {
    if request == Request::Quit {
        return background::quit(cx);
    }
    if window::app(cx).is_some() {
        return window::with(cx, |app, window, cx| app.answer(request, window, cx));
    }
    let waiting = cx.default_global::<Waiting>();
    waiting.requests.push(request);
    if !std::mem::replace(&mut waiting.opening, true) {
        crate::open_window(cx);
    }
}

/// Whether a window was asked for.
pub fn wanted(cx: &App) -> bool {
    cx.try_global::<Waiting>().is_some_and(|waiting| waiting.opening)
}

/// The requests the first window finds when it opens.
pub fn waiting(cx: &mut App) -> Vec<Request> {
    std::mem::take(&mut cx.default_global::<Waiting>().requests)
}

/// The links among the arguments of a launch.
pub fn links(args: &[String]) -> Vec<String> {
    args.iter().skip(1).filter(|arg| !arg.starts_with('-')).cloned().collect()
}

impl AppWindow {
    pub fn answer(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        if request == Request::Quit {
            return background::quit(cx);
        }
        background::present(window, cx);
        match request {
            Request::Show | Request::Quit => {}
            Request::Open(links) => links.iter().for_each(|link| self.open_link(link, window, cx)),
            Request::Message { key, message } => self.open_notification(&key, &message, window, cx),
            Request::Reply { key, message, text } => self.reply_notification(&key, &message, &text, window, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    #[test]
    fn a_launch_hands_over_its_links_and_no_option() {
        let args = ["rocket-vibe-gpui", "--background", "rocketvibe://room/r1?host=chat.example"].map(str::to_owned);
        assert_eq!(super::links(&args), ["rocketvibe://room/r1?host=chat.example"]);
        assert!(super::links(&args[..2]).is_empty());
    }
}
