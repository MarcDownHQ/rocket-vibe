# Desktop app in GPUI (port under way)

`apps/desktop/crates/rv-gpui`, binary `rocket-vibe-gpui`: the interface that will replace [rv-gtk](desktop-gtk.md) on Linux, Windows and macOS ([DEC-20261225-4f16a7](../decisions/DEC-20261225-4f16a7-gpui-desktop.md)). It is not released yet; `desktop.yml` tests it on Linux, `desktop-gpui.yml` on Windows and macOS. The GTK app is the reference for what each screen does; a module has the name of its GTK counterpart. What neither app needs an interface for lives in [rv-core](desktop-core.md) or `rv-desktop`.

## Structure

- `main.rs` starts the services, the window and `keys.rs`, which sees every key before the fields do.
- `window.rs` is the root (`AppWindow`): sign-in page or chat page, the rail, the background accounts (`Supervisor`), account changes. `window_links.rs` follows links and notifications, `window_notify.rs` shows notifications, `window_rings.rs` the calls of accounts in the background.
- `chat.rs` is the page of the open account (`ChatPage`), split by subject in `chat_*.rs`: `chat_view` draws it, `chat_rows` handles message events, `chat_rooms` opens dialogs and rooms, `chat_native` and `chat_whatsapp` hold what these accounts do differently. `sidebar.rs` and `room_row.rs` draw the room list, `thread.rs` the thread page.
- `message_list.rs`, `rows.rs`, `markdown_view.rs`, `rich.rs`, `selection.rs` and `cards.rs` draw messages. Selection runs across messages, so every text goes through `rich.rs`.
- `login.rs` is the sign-in page, its steps in `login/`: `probe` asks the address what server it is, `steps` the second factor and the account codes, `providers` the sign-ins of Infomaniak, Slack and Microsoft, `recovery` the mail with a recovery code, `view` draws it. What a sign-in asks and what its answer means is `rv_desktop::sign_in`. An answer that comes after the page was left is dropped (`generation`), and the secrets typed go with the page.
- `instance.rs`, `background.rs`, `badge.rs`, `notifier.rs`, `updater.rs` and `smoke.rs` are the app in its desktop, described below.
- `ui.rs` holds what every screen shares: tasks, toasts, dialogs, menus, popovers. `widgets.rs` holds the tiles, badges and pill fields, `style.rs` the tokens, `media.rs` decoded pictures.

## Web pages on Linux

GPUI cannot show a web page. On Linux those pages open in a window of a separate process, `apps/desktop/crates/rv-web` (binary `rocket-vibe-web`, WebKitGTK); on Windows and macOS `rv-native` shows them.

- `rv_desktop::web_helper` starts it and holds the protocol: one JSON object a line, `Order` on its standard input, `Event` on its standard output. A line it does not know is skipped, so a new page is one more order and its events. Nothing goes on its command line, so an order may carry a secret.
- `Order::Play` shows a YouTube, Dailymotion or Vimeo video in the page of `rv_core::player`. `Event::Browse` gives an address to open in the browser, `Event::Closed` is always the last one.
- `Order::SignIn` shows Infomaniak's or Slack's sign-in. The page that would leave with the answer is stopped before it loads and its address comes back, for Slack with the session's cookies, which are then wiped.
- Dropping the `Helper` closes the window, and so does the end of the app. The page keeps nothing on disk and gets no camera or microphone.
- It is looked for in `RV_WEB_HELPER`, beside the app, then in the `PATH`; without it a video opens in the browser. It needs `webkitgtk-6.0`, so it is built and run in the Fedora container.

## In the desktop

- **One instance.** Whatever reaches the app from outside is an `instance::Request`: a later launch, a `rocketvibe://` link, a click or a reply on a notification of an earlier run. Without a window it waits for the one it opens. `instance::bus` hears them on Linux: it owns `com.rocketvibe.app` on the session bus and serves the interfaces GApplication gives the GTK app (`org.freedesktop.Application`, `org.gtk.Application`, `org.gtk.Actions`), with the same actions, so the desktop file, the D-Bus service and the notifications on screen work with either app. `--gapplication-service` starts without a window and ends after ten seconds if nobody asks for one. rv-native does it on Windows, GPUI on macOS.
- **Closing** quits on Linux. On Windows and macOS the app keeps running if the setting says so: `background::hide` and `present`, the tray from rv-native.
- **Notifications.** `notifier.rs` chooses who shows them. `notifier/desktop.rs` is the Linux service: one tokio task owns what is on screen, takes `Order`s and tells what the user did, so each room has one notification and one request on its way at a time. Vibez messages go through the portal or GNOME Shell (`notifier/portal.rs`), whose actions start the app again. `notifier/cards.rs` draws RocketVibe's own cards, offered on Windows. What the user did comes back as `rv_native::Event` to `window_notify.rs`.
- **A ringing call** is `Notifier::show_call`; its answer goes to the handler given to `set_call_handler`.
- **Updates.** `updater.rs` puts a card in the sidebar (`ChatPage::notice`); `rv_desktop::updater` finds, checks and installs. The app that restarts replaces its own process once it has quit.
- **Checks.** `smoke.rs` lists the `RV_SMOKE_…` variables this app reads. `RV_BIN=target/gpui/debug/rocket-vibe-gpui scripts/check-notification-activation.sh` starts it cold over D-Bus. Never start a build on a session bus where the released app runs: it has the same name and would only raise its window.

## Rules

- **State.** A page is an `Entity`; a child tells its parent through `EventEmitter`, never by holding it. Code without the page at hand uses `window::chat(cx)`, `window::app(cx)` or `window::with`.
- **Work off the main thread.** `cx.work` and `cx.work_in` (`ui::Tasks`) run a future on tokio and come back to the view, or never if it is gone. The answer checks that the account or room is still the same. Nothing blocks a frame: no network, file or decoding in `render`.
- **Text size.** `style::fs(size)` follows the zoom; everything else is in plain `px`.
- **Colors and fonts** come from `style.rs`, icons from Lucide through `assets::icon`.
- **Closing.** A click outside, Escape and Cancel all close a dialog, menu or popover without running it: `ui::dialog`, `ui::confirm`, `ui::notice`, `ui::menu`, `ui::popup` and `ui::popover` do.
- **Accessibility.** What is clickable has an `id`, a `role` and an `aria_label`.
- **Lists** that can be long use `list` with a `ListState`, spliced by the difference and never reset, so nothing jumps.

## Pitfalls

- `KeyBinding::new` panics on a keystroke it does not know, `secondary-…` included: write `cmd-` or `ctrl-` by platform.
- `open_window` answers later: what depends on the window goes in its task.
- `use gpui_kit::*` also brings a `test` attribute: a test module that imports `super::*` adds `use core::prelude::v1::test;`.
- An entity being updated cannot be read again: a child emits, or the work goes through `cx.defer`.
- `TextLayout` panics when asked before it was painted.
- A window without focus is capped at 30 frames per second unless `inactive_frame_interval` is `None`.

## Sources

- [`apps/desktop/crates/rv-gpui/src/main.rs`](../../apps/desktop/crates/rv-gpui/src/main.rs)
- [`apps/desktop/crates/rv-gpui/src/window.rs`](../../apps/desktop/crates/rv-gpui/src/window.rs)
- [`apps/desktop/crates/rv-gpui/src/chat.rs`](../../apps/desktop/crates/rv-gpui/src/chat.rs)
- [`apps/desktop/crates/rv-gpui/src/message_list.rs`](../../apps/desktop/crates/rv-gpui/src/message_list.rs)
- [`apps/desktop/crates/rv-gpui/src/ui.rs`](../../apps/desktop/crates/rv-gpui/src/ui.rs)
- [`apps/desktop/crates/rv-gpui/src/style.rs`](../../apps/desktop/crates/rv-gpui/src/style.rs)
- [`.github/workflows/desktop-gpui.yml`](../../.github/workflows/desktop-gpui.yml)
