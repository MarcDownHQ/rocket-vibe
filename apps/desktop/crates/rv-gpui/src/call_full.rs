//! A camera or a shared screen alone on the whole display. Escape, a double
//! click or its button come back; it closes with the picture it shows.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::*;
use rv_core::voice::{VideoSource, VoiceController};
use rv_desktop::voice::track_present;

use crate::call_parts::{corner_button, video};

struct Full {
    voice: VoiceController,
    identity: String,
    source: VideoSource,
    focus: FocusHandle,
}

/// The display full screen now: one at a time.
#[derive(Default)]
struct Shown(Option<AnyWindowHandle>);

impl Global for Shown {}

/// `follows`: when someone else takes the share over, their screen shows instead.
pub fn open(
    voice: &VoiceController,
    identity: &str,
    source: VideoSource,
    follows: bool,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(shown) = cx.default_global::<Shown>().0
        && shown.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    // On the screen the app's window is on, not the primary one.
    let display = window.display(cx);
    let bounds = display.as_ref().map_or_else(|| window.bounds(), |display| display.bounds());
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Fullscreen(bounds)),
        display_id: display.map(|display| display.id()),
        titlebar: None,
        app_id: Some(rv_desktop::APP_ID.to_owned()),
        inactive_frame_interval: None,
        ..Default::default()
    };
    let (voice, identity) = (voice.clone(), identity.to_owned());
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            cx.spawn_in(window, async move |this: WeakEntity<Full>, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(250)).await;
                    if this.update_in(cx, |this, window, cx| this.look(follows, window, cx)).is_err() {
                        return;
                    }
                }
            })
            .detach();
            Full { voice, identity, source, focus }
        })
    });
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = opened.await {
            cx.update(|cx| cx.set_global(Shown(Some(handle))));
        }
    })
    .detach();
}

/// Closes the picture shown full screen, if there is one.
pub fn close(cx: &mut App) {
    if let Some(shown) = cx.default_global::<Shown>().0.take() {
        cx.defer(move |cx| {
            let _ = shown.update(cx, |_, window, _| window.remove_window());
        });
    }
}

impl Full {
    fn look(&mut self, follows: bool, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.voice.snapshot();
        if track_present(&now, &self.identity, self.source) {
            return;
        }
        match now.participants.iter().find(|p| p.screen).filter(|_| follows && now.ended.is_none()) {
            Some(sharer) => {
                self.identity = sharer.identity.clone();
                cx.notify();
            }
            None => window.remove_window(),
        }
    }
}

impl Render for Full {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("full")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .bg(black())
            .on_key_down(|event, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            })
            .on_click(|event, window, _| {
                if event.click_count() == 2 {
                    window.remove_window();
                }
            })
            .child(video(&self.voice, &self.identity, self.source, false, window, cx))
            .child(
                corner_button("full-exit", IconName::Minimize, "voice_session.exit_fullscreen")
                    .on_click(|_, window, _| window.remove_window()),
            )
    }
}
