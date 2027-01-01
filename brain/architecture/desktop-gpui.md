# Desktop app in GPUI

`apps/desktop/crates/rv-gpui`, program `rocket-vibe`: the desktop app on Linux, Windows and macOS, which replaces [rv-gtk](desktop-gtk.md) ([DEC-20261225-4f16a7](../decisions/DEC-20261225-4f16a7-gpui-desktop.md)). `desktop.yml` tests it on Linux and makes the packages of the three systems, `desktop-gpui.yml` tests it on Windows and macOS. The GTK app is the reference for what each screen does; a module has the name of its GTK counterpart. What neither app needs an interface for lives in [rv-core](desktop-core.md) or `rv-desktop`.

## Structure

- `main.rs` starts the services, the window and `keys.rs`, which sees every key before the fields do.
- `window.rs` is the root (`AppWindow`): sign-in page or chat page, the rail, the background accounts (`Supervisor`), account changes. `window_links.rs` follows links and notifications, `window_notify.rs` shows notifications, `window_rings.rs` the calls of accounts in the background.
- `chat.rs` is the page of the open account (`ChatPage`), split by subject in `chat_*.rs`: `chat_view` draws it, `chat_rows` handles message events, `chat_rooms` opens dialogs and rooms, `chat_native` and `chat_whatsapp` hold what these accounts do differently. `sidebar.rs` and `room_row.rs` draw the room list, `thread.rs` the thread page.
- `message_list.rs`, `rows.rs`, `markdown_view.rs`, `rich.rs`, `selection.rs` and `cards.rs` draw messages. Selection runs across messages, so every text goes through `rich.rs`.
- `login.rs` is the sign-in page, its steps in `login/`: `probe` asks the address what server it is, `steps` the second factor and the account codes, `providers` the sign-ins of Infomaniak, Slack and Microsoft, `recovery` the mail with a recovery code, `view` draws it. What a sign-in asks and what its answer means is `rv_desktop::sign_in`. An answer that comes after the page was left is dropped (`generation`), and the secrets typed go with the page. A Rocket.Chat email challenge requests the first code only if needed. Resend uses the same server and username and keeps any typed code.
- `instance.rs`, `background.rs`, `badge.rs`, `notifier.rs`, `updater.rs` and `smoke.rs` are the app in its desktop, described below.
- `settings.rs` and `admin.rs` list the categories of the settings and of the administration, each a page of its own in `settings/` or `admin/`, `admin_emoji.rs`, `admin_invitations.rs`. `form.rs` holds what they are made of: `Sidebar`, the dialog with its categories; `Host`, what a page may ask of it (`push` a subpage, `select`, badge, close); `Group` and the rows (switch, choice, text, number, button, expander). A page is built the first time it is shown.
- `composer.rs` is the message field of the room and of the thread (`Composer`), drawn by `composer_view.rs`. `completion.rs` completes people, emoji and commands, `format.rs` styles the Markdown being typed and wraps it from the toolbar, `staged.rs` holds the files waiting to go, `attach.rs` where they come from, `social.rs` stickers, GIFs, polls and game nights, `scheduled.rs` the date picker and the scheduled messages.
- `actions_menu.rs` is the menu of a message, with `reactions.rs`, `emoji_picker.rs` and `reminders.rs`.
- Calls: `chat_voice.rs` is a Vibez account's voice (page, bar, occupants, rings), `chat_calls.rs` joins a call each provider's way and holds the prompt of a ringing one, `native_call.rs` is the window of a call the sidecar carries (it stays after the end and says why, and Teams retries start a fresh voice session in that window), `call_chat.rs` its conversation, `call_window.rs` the calls that open a web page. `tile_grid.rs`, `call_parts.rs`, `call_full.rs` and `voice_menu.rs` draw what the page and the window share; `frames.rs` turns the sidecar's RGBA frames into textures off the main thread.
- `ui.rs` holds what every screen shares: tasks, toasts, dialogs, menus, popovers. `widgets.rs` holds the tiles, badges and pill fields, `style.rs` the tokens, `media.rs` decoded pictures.

## Web pages on Linux

GPUI cannot show a web page. On Linux those pages open in a window of a separate process, `apps/desktop/crates/rv-web` (binary `rocket-vibe-web`, WebKitGTK); on Windows and macOS `rv-native` shows them.

- `rv_desktop::web_helper` starts it and holds the protocol: one JSON object a line, `Order` on its standard input, `Event` on its standard output. A line it does not know is skipped, so a new page is one more order and its events. Nothing goes on its command line, so an order may carry a secret.
- `Order::Play` shows a YouTube, Dailymotion or Vimeo video in the page of `rv_core::player`. `Event::Browse` gives an address to open in the browser, `Event::Closed` is always the last one.
- `Order::SignIn` shows Infomaniak's or Slack's sign-in. The page that would leave with the answer is stopped before it loads and its address comes back, for Slack with the session's cookies, which are then wiped. Linux hands external links and user-requested popups to the browser. A widget created by a click can inherit the gesture in WebKit, so an ordinary navigation also has to be a link click to leave the window.
- Dropping the `Helper` closes the window, and so does the end of the app. The page keeps nothing on disk and gets no camera or microphone.
- It is looked for in `RV_WEB_HELPER`, beside the app, then in the `PATH`; without it a video opens in the browser. It needs `webkitgtk-6.0`, so it is built and run in the Fedora container.

## Cards, video and files

- `cards.rs` lays out what a message carries beside its text and hands each kind to its module: `pictures.rs`, `video.rs`, `files.rs` (with `previews.rs`), `player.rs`, `social_card.rs`, `workflow_forms.rs`, `card_actions.rs`. A card has its final size before its picture is there, so nothing moves while it loads.
- `viewer.rs` shows pictures large, `gallery.rs` a room's media and files, `export.rs` writes a room to a file.
- `frames.rs` is the only file that touches GPUI's dynamic textures. A producer on any thread pushes BGRA frames in a `Feed`, which keeps the latest one; a `Screen` uploads it and draws it. `Frame::from_rgba` takes the RGBA of the call sidecar.
- `gst_stream.rs` plays a file with GStreamer into a `Screen` on all three systems, `controls.rs` is its bar. On Windows, the package includes the H.264 parser and OpenH264 alongside the Media Foundation AAC decoder. The MP4 smoke requires a picture in the screen texture. The app needs GStreamer's own plugins beside it (`isomp4`, `matroska`, a decoder), as the GTK packages bring them.
- `translation.rs` keeps the answers under messages in one global entity, `translation_settings.rs` is their page. The composer opens a separate preview in `translation/draft.rs` to check translations in both directions. In conversation details, `translation/conversation.rs` sets the source language or stops the rule. It suggests a source only when eligible translations agree. Cancelling a target edit restores the language of the displayed result. Hiding translations pauses new automatic requests for that account and room until shown again or signed out. Showing them restores cached results and checks visible messages for new work. Custom actions run independently.

## In the desktop

- **One instance.** Whatever reaches the app from outside is an `instance::Request`: a later launch, a `rocketvibe://` link, a click or a reply on a notification of an earlier run. Without a window it waits for the one it opens. `instance::bus` hears them on Linux: it owns `com.rocketvibe.app` on the session bus and serves the interfaces GApplication gives the GTK app (`org.freedesktop.Application`, `org.gtk.Application`, `org.gtk.Actions`), with the same actions, so the desktop file, the D-Bus service and the notifications on screen work with either app. `--gapplication-service` starts without a window and ends after ten seconds if nobody asks for one. rv-native does it on Windows, GPUI on macOS.
- **Closing** quits on Linux. On Windows and macOS the app keeps running if the setting says so: `background::hide` and `present`, the tray from rv-native.
- **Notifications.** `notifier.rs` chooses who shows them. `notifier/desktop.rs` is the Linux service: one tokio task owns what is on screen, takes `Order`s and tells what the user did, so each room has one notification and one request on its way at a time. Vibez messages go through the portal or GNOME Shell (`notifier/portal.rs`), whose actions start the app again. `notifier/cards.rs` draws RocketVibe's own cards, offered on Windows. What the user did comes back as `rv_native::Event` to `window_notify.rs`.
- **A ringing call** is `Notifier::show_call`; its answer goes to the handler given to `set_call_handler`.

- The Linux notification bus test runs in desktop CI on a private session bus. It verifies call expiry, dismissal and room replacement. A pending picture loses its place when the room is read or a newer message arrives.
- **Updates.** `updater.rs` puts a card in the sidebar (`ChatPage::notice`); `rv_desktop::updater` finds, checks and installs. The app that restarts replaces its own process once it has quit.
- **UI checks.** `scripts/ui-checks.sh [-j N] [CHECK...]` drives the built app against a new Vibez server, [from outside](../decisions/DEC-20261225-1c723b-gpui-ui-checks.md): each `tests/ui/check_*.py` reads the screen as a screen reader does and sends real clicks and keys. `RV_BIN` names another build, `VIBEZ_IMAGE` another server. `check_whatsapp` runs `fake-whatsapp-sidecar`, a pretend phone, and `check_calls` `fake-voice-sidecar`, a pretend microphone and speaker: both are built from `rv-core` and expected beside the app. `check_email` reads the server's mails from the folder `RV_UI_MAIL`, which `tests/ui/mail.py` fills. `check_translation` uses a local HTTPS provider to count requests before, during and after a pause. Before each launch, including a restart, the driver unlocks the check’s private GNOME keyring and waits for the Secret Service to own its D-Bus name. The debug executable embeds the toolkit icons so the window looks the same outside the build container. A failure leaves a picture in `artifacts/ui` and prints what was on screen. On a machine with Xvfb, at-spi2-core, python-gobject and ImageMagick, `tests/ui/run.py` runs alone against `RV_UI_SERVER`.
- **Checks from inside.** `smoke.rs` lists the `RV_SMOKE_…` variables this app reads. `smoke/gallery.rs` needs no server: sample messages, files that must play, the call window, the player, a soak. `RV_BIN=target/gpui/debug/rocket-vibe scripts/check-notification-activation.sh` starts it cold over D-Bus. Never start a build on a session bus where the released app runs: it has the same name and would only raise its window.

## Packages

- The program is `rocket-vibe`, with no toolkit in its name ([DEC-20261225-387dd3](../decisions/DEC-20261225-387dd3-gpui-ships.md)). `package-build.sh`, `package-appimage.sh`, `package-windows.sh` (then Inno Setup) and `package-macos.sh` make the packages; `desktop.yml` runs them for a tag or by hand.
- **Coming from the GTK app.** Settings, accounts and stored messages stay where they were: both apps read them through `rv-desktop` and `rv-core`. The packages keep their name, the desktop file and the application ID, so each one upgrades the GTK app's. On Windows the installer removes the program, libraries and data GTK needed and points the start at login to the new program (`data/windows/rocket-vibe.iss`).
- `rv_desktop::bundle` finds what the package carries: `program(name)` the executables beside the app, `gstreamer()` the plugins of a macOS bundle, which must be set before GStreamer starts.
- The AppImage carries `rocket-vibe-web` and WebKitGTK, the Vulkan and OpenGL drivers of Intel and AMD, and Noto Color Emoji, which `style.rs` loads from `share/fonts`: a system without an emoji font would show boxes.
- The .deb, .rpm and Arch packages (`scripts/package-build.sh`, `packaging/nfpm.yaml`) depend on the distribution's WebKitGTK, GStreamer and a Vulkan driver, and recommend its emoji font. GPUI needs no libadwaita, so the .deb is built on Ubuntu 24.04 and fits later ones and Debian 13. `scripts/check-package-linux.sh` installs each in a new container and draws the gallery there.
- **Drivers.** GPUI needs Vulkan or OpenGL 4; nothing draws without. NVIDIA's comes from the system. When no bundled driver finds a card (a virtual machine), the AppImage starts itself once more with the system's drivers, where distributions install Mesa's software one (`updater::relaunch_with_system_drivers`): bundling it would add LLVM, 165 MB. Mesa 23 (Ubuntu 22.04) draws nothing with it, Mesa 25 does. If that fails too, `rocket-vibe-web` says so in a window (`Order::Say`) and the app ends.
- `logs::install_rust` writes the warnings of GPUI and wgpu to standard error: they name the driver that failed.
- `check-appimage.sh`, `check-package-windows.ps1` and `check-package-macos.sh` try a package on a CI machine.

## Rules

- **State.** A page is an `Entity`; a child tells its parent through `EventEmitter`, never by holding it. Code without the page at hand uses `window::chat(cx)`, `window::app(cx)` or `window::with`.
- **Work off the main thread.** `cx.work` and `cx.work_in` (`ui::Tasks`) run a future on tokio and come back to the view, or never if it is gone. The answer checks that the account or room is still the same. Nothing blocks a frame: no network, file or decoding in `render`.
- **Text size.** `style::fs(size)` follows the zoom; everything else is in plain `px`.
- **Emoji.** A root element takes the app's font with `.sans()`, a hand-made `TextRun` with `style::face`: both name the colour emoji font after it. `.font_family(style::SANS)` alone leaves Linux to pick a black and white one.
- **Colors and fonts** come from `style.rs`, icons from Lucide through `assets::icon`.
- **Closing.** A click outside, Escape and Cancel all close a dialog, menu or popover without running it: `ui::dialog`, `ui::confirm`, `ui::notice`, `ui::menu`, `ui::popup` and `ui::popover` do.
- **Forms.** What is typed in a form comes back when it opens again, until it is sent: `kept::keep` on each field as it is built, `kept::forget` once the server took it. Never on a password, a code or an API key.
- **Title bar**: the system draws it on Linux when it offers to; everywhere else (`title_bar.rs`: Windows, macOS, GNOME) the app draws its own, on the main window and the call windows alike.
- **What is clicked is also pressed**: a row, chip or tile takes `.pressable(Role::…)` (`ui::Pressable`) instead of a bare role: Tab reaches it, Enter presses it, a ring shows it, and the mouse leaves the focus in the message being written.
- **Escape** closes, one at a time, a dialog or popover, the suggestions, then the open thread.
- **Linux clipboards**: the toolkit reads words and pictures only, so files copied in a file manager come through `arboard` (`clipboard.rs`), and a message field and the messages fill and paste the middle-click one (`primary.rs`); one-line fields stay out of it, as they can be passwords.
- **What the toolkit cannot do yet**, and GTK does: hide a draft's Markdown marks away from the caret or draw its code and headings in another font (they stay, dimmed), take a picture dragged from a page rather than a file, and filter a file chooser by type.
- **Dialogs** opened straight from `window.open_dialog` go through `ui::framed`, which centres them and their title.
- **Menus.** `ui::menu_rows` gives each row the keyboard; the popover layer moves through them.
- **Accessibility.** What is clickable has an `id`, a `role` and an `aria_label`. A text is given as `readable(text)`: a plain string is drawn, but a screen reader is not told of it. The same words twice from one place need parents with ids of their own (a row's id, its index), or a debug build stops with "Duplicate a11y node id" while a screen reader is on.
- **Lists** that can be long use `list` with a `ListState`, spliced by the difference and never reset, so nothing jumps.

## Pitfalls

- `KeyBinding::new` panics on a keystroke it does not know, `secondary-…` included: write `cmd-` or `ctrl-` by platform.
- `open_window` answers later: what depends on the window goes in its task.
- An answer that takes a while (a file chooser, a picture written to disk) can come after another room is open: `Composer::stage_in` puts the files in the room they were chosen for.
- GPUI does not read `text/uri-list` from a Wayland clipboard: files copied in a file manager arrive as text or not at all. `attach::from_uris` accepts `file://` lines.
- `Input` and `Textarea` ignore the text size of their parent: call `.text_size()` on the element itself.
- `use gpui_kit::*` also brings a `test` attribute: a test module that imports `super::*` adds `use core::prelude::v1::test;`.
- An entity being updated cannot be read again: a child emits, or the work goes through `cx.defer`.
- A click on a button does not give the keyboard to what is around it. What must hear Escape takes the focus itself, as the settings do when a subpage opens.
- A `canvas` has no size of its own: without `.size_full()` it paints nothing.
- `ListState::remeasure_items` over the row the list rests on loses the bottom: pin the list again when it was there.
- `TextLayout` panics when asked before it was painted.
- A window without focus is capped at 30 frames per second unless `inactive_frame_interval` is `None`.

## Sources

- [`apps/desktop/crates/rv-gpui/src/main.rs`](../../apps/desktop/crates/rv-gpui/src/main.rs)
- [`apps/desktop/crates/rv-gpui/src/window.rs`](../../apps/desktop/crates/rv-gpui/src/window.rs)
- [`apps/desktop/crates/rv-gpui/src/chat.rs`](../../apps/desktop/crates/rv-gpui/src/chat.rs)
- [`apps/desktop/crates/rv-gpui/src/message_list.rs`](../../apps/desktop/crates/rv-gpui/src/message_list.rs)
- [`apps/desktop/crates/rv-gpui/src/form.rs`](../../apps/desktop/crates/rv-gpui/src/form.rs)
- [`apps/desktop/crates/rv-gpui/src/kept.rs`](../../apps/desktop/crates/rv-gpui/src/kept.rs)
- [`apps/desktop/crates/rv-gpui/src/cards.rs`](../../apps/desktop/crates/rv-gpui/src/cards.rs)
- [`apps/desktop/crates/rv-gpui/src/frames.rs`](../../apps/desktop/crates/rv-gpui/src/frames.rs)
- [`apps/desktop/crates/rv-gpui/src/gst_stream.rs`](../../apps/desktop/crates/rv-gpui/src/gst_stream.rs)
- [`apps/desktop/crates/rv-gpui/src/translation.rs`](../../apps/desktop/crates/rv-gpui/src/translation.rs)
- [`apps/desktop/crates/rv-gpui/src/ui.rs`](../../apps/desktop/crates/rv-gpui/src/ui.rs)
- [`apps/desktop/crates/rv-gpui/src/style.rs`](../../apps/desktop/crates/rv-gpui/src/style.rs)
- [`apps/desktop/crates/rv-gpui/src/smoke/gallery.rs`](../../apps/desktop/crates/rv-gpui/src/smoke/gallery.rs)
- [`apps/desktop/crates/rv-desktop/src/bundle.rs`](../../apps/desktop/crates/rv-desktop/src/bundle.rs)
- [`apps/desktop/scripts/check-appimage.sh`](../../apps/desktop/scripts/check-appimage.sh)
- [`apps/desktop/scripts/check-package-windows.ps1`](../../apps/desktop/scripts/check-package-windows.ps1)
- [`apps/desktop/scripts/check-package-macos.sh`](../../apps/desktop/scripts/check-package-macos.sh)
- [`.github/workflows/desktop-gpui.yml`](../../.github/workflows/desktop-gpui.yml)
