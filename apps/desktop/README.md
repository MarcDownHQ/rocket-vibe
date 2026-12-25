# RocketVibe desktop

Desktop Rocket.Chat client in Rust (Mattermost and kChat too, `../../docs/MATTERMOST.md`):
GTK 4 + libadwaita on top of a UI-free protocol core. It ports the mobile app's `lib/` (`../mobile`), whose tests are
the spec. Commands below run from `apps/desktop/`; the Rocket.Chat test server
is the repository's `docker/`, seeded by its `scripts/seed.mjs`.

Nine login-icon activations unlock the experimental [Slack server kind](../../docs/SLACK_PREVIEW.md) and the
[Teams server kind](../../brain/architecture/teams.md), signed in with a Microsoft device code.

## Build

Everything builds in a Fedora 44 container (cargo registry cached in the
`rv-cargo` volume), so the host needs no Rust or GTK headers:

```sh
scripts/build.sh                  # fmt check, clippy -D warnings, tests, build
PROFILE=release scripts/build.sh
```

The container ships the same GTK 4.22 and libadwaita 1.9 as a Fedora 44 host,
so the binary runs natively:

```sh
./target/debug/rocket-vibe-gtk
```

The session token lives in the Secret Service (KWallet or GNOME Keyring),
never on disk.

What the Android app does and where this one stands: `brain/parity.md`.

An experimental [native-server pilot](../../docs/NATIVE_DESKTOP_PILOT.md) is also
available: discovery selects Rocket.Chat or Vibez per account in the same
GTK and SwiftUI chat interfaces, with isolated native caches, durable outboxes and drafts.
The Rust engine is exposed to SwiftUI through an explicit UniFFI API.

GTK's Room information dialog offers **Change channel image** on Rocket.Chat
with `edit-room` permission and on Vibez for room owners when the server
announces `room_avatars`. Pick a PNG or JPEG up to 2 MiB; channel photos refresh
without restarting. Vibez keeps interrupted uploads available to resume.
SwiftUI displays native channel photos but does not yet offer the image editor.

## Local MCP control

Sign in with the desktop app, which can stay open. Configure a trusted MCP host to
launch the GTK binary as the same user with access to the unlocked keyring.
For a debug build, replace the path below with the absolute path to the executable.

```json
{
  "mcpServers": {
    "rocket-vibe": {
      "command": "/path/to/apps/desktop/target/debug/rocket-vibe-gtk",
      "args": ["--mcp"]
    }
  }
}
```

This runs without a display and uses stdin and stdout. Call `list_accounts`,
then `list_rooms` with an account ID. Use the returned room ID and account ID
for `read_messages` or `search_messages`. `list_messages` reads a date range in
every room of the account. Follow `nextCursor` until it is null and check
`complete` and `gaps` before concluding that nothing was written. Append `"--account", "ID"` to the
arguments to restrict access to one account. Append `"--allow-send"` only if
the host should also have `send_message`. A submitted message can still fail.
Verify the room before retrying.

The host can read chat content. Reads leave no trace: nothing is marked read or
sent and presence does not change. `send_message` needs the app closed. It starts
normal sync, including presence and pending outbox work, and locks the GTK
profile until the host closes stdin or stops the server.
See [tools and limits](../../brain/features/local-mcp.md) for arguments, room
restrictions and the isolated `scripts/mcp-smoke.sh` test.

### Isolated GTK testing

Add a second server under `mcpServers` after running `scripts/build.sh`.
Use the absolute path to the script in this checkout.

```json
{
  "rocket-vibe-ui": {
    "command": "/path/to/apps/desktop/scripts/mcp-ui.sh"
  }
}
```

The script runs the debug app on a private Xvfb display inside the Fedora
build image. It starts signed out, with a temporary home and keyring. Docker
networking is disabled by default. Only for a trusted test server, add
`"args": ["--host-network"]` to allow host networking. Use test accounts only.
UI automation can activate any available action, including sending, regardless
of the separate chat server's flags. Field values and screenshots can contain
sensitive data. Do not pass real credentials through MCP.

Call `ui_snapshot` for current control IDs. Use `ui_fill` with `id` and `text`,
`ui_select` with `id` and a zero-based `index`, or `ui_click` with `id`.
`ui_screenshot` returns the active GTK window as a PNG. A new snapshot
invalidates earlier IDs. These tools operate on GTK controls directly.
Run `python3 tests/mcp_ui.py` to exercise them offline.

With `RV_APP=gpui` the same script drives the GPUI app, through what it tells a
screen reader and a real mouse and keyboard (`tests/ui/serve.py`). A list is
opened with `ui_click` and its choices are controls of the next snapshot;
`ui_key` presses a key, and stands in for `ui_select`.
`RV_APP=gpui` needs the debug app from `scripts/build.sh`, or `RV_BIN`.

## Desktop integration

Calls open in a window of the app, locked on the meeting's origin: WebView2 on
Windows (the Edge runtime Windows 10 and 11 carry; the package ships its loader,
`WebView2Loader.dll`), WKWebView on macOS (camera and microphone entitlements and
usage strings in the bundle). Linux distributions build WebKitGTK without WebRTC,
so there a call opens as an app window of Chromium, Chrome, Brave, Edge or
Vivaldi (`--app`, with its own profile in the data folder) when one is on the
PATH, and in the default browser otherwise. The call card's info button gives
the meeting link without the joiner's token.

On Windows, the installer from CI (`rocket-vibe-desktop-<version>-windows-x86_64-setup.exe`,
built from `data/windows/rocket-vibe.iss`) installs for the current user, adds a Start
menu entry and registers `rocketvibe://` links. On Windows the app is not
single-instance (that goes through D-Bus), so a link opens a second window;
text goes through fontconfig, which avoids a cairo abort and keeps the bundled
fonts; warnings go to `%LOCALAPPDATA%\rocket-vibe-rs\rocket-vibe.log` when the
app has no console, the previous run's in `rocket-vibe.previous.log` beside it. On every
system a panic is appended to `crash.log` in the same cache folder, with its backtrace;
Settings, App category (About), shows the folder and opens it.

On macOS, the DMG from CI holds `RocketVibe.app` (Apple Silicon, macOS 15 or later),
built by `scripts/package-macos.sh`: GTK, libadwaita, GStreamer and their libraries
inside, `rocketvibe://` declared. The binary itself points GTK, GStreamer and
fontconfig at the bundle (`crates/rv-gtk/src/macos.rs`): under the hardened runtime,
permissions such as the microphone belong to the signed executable. Text goes through
fontconfig, which loads the bundled fonts, and drawing through GTK's software
renderer, which draws emoji where its OpenGL renderer did not (`GSK_RENDERER=gl` to
compare). With `MACOS_SIGN_IDENTITY` the script signs with that Developer ID
(hardened runtime, `data/macos/entitlements.plist`); CI then has Apple notarize the DMG
and staples the ticket, so it opens without any prompt. Without an identity it signs
ad-hoc, and the app needs one "Open Anyway" in Privacy & Security the first time.

On Linux, the AppImage runs on any distribution, old ones included, and needs
nothing installed: to install it for the current user (no root), with a launcher
entry, its icon and `rocketvibe://` links, and to update it later:

```sh
curl -fsSL https://raw.githubusercontent.com/MarcDownHQ/rocket-vibe/master/apps/desktop/scripts/install.sh | sh
curl -fsSL https://raw.githubusercontent.com/MarcDownHQ/rocket-vibe/master/apps/desktop/scripts/install.sh | sh -s -- --uninstall
```

The script (`scripts/install.sh`, curl or wget) takes the newest `desktop-v*`
release's `rocket-vibe-desktop-<version>-linux-x86_64.AppImage` into
`~/.local/bin/rocket-vibe.AppImage`, only once its release signature (`<asset>.minisig`)
verifies against the pinned release key, with `minisign` or else OpenSSL 3. With
neither installed it refuses and says how to get minisign; `sh -s -- --insecure-skip-verify`
installs without the check. The app's update card then replaces that file in
place. The AppImage is built by `scripts/package-appimage.sh`, in pkgforge-dev's Arch
Linux image (`scripts/appimage-build.sh`): Anylinux's quick-sharun gathers the binary
with every library it loads, glibc and its loader included, GTK, libadwaita, GStreamer
with its codecs (H.264 and AAC through libav, Opus and Ogg for voice messages), WebKitGTK
for the inline video player, Mesa,
the Adwaita icons, the Hunspell dictionaries and Noto Color Emoji; its runtime mounts
it with FUSE when there is one, and otherwise runs it from namespaces or a temporary
extraction. A bug report from the AppImage therefore runs the same libraries everywhere.
Uninstalling leaves the accounts and messages in `~/.config/rocket-vibe-rs` and
`~/.local/share/rocket-vibe-rs`.

The release also carries packages that use the system's libraries (GTK 4.12 and
libadwaita 1.6 or later, WebKitGTK 6.0, GStreamer): a `.deb` for Debian 13 and Ubuntu
26.04 or later, an `.rpm` for Fedora 44 or later and an Arch package
(`.pkg.tar.zst`, `sudo pacman -U` it), built by `scripts/package-linux.sh` from
`packaging/nfpm.yaml`. They install into `/usr/bin` and register the launcher entry
and the `rocketvibe://` links; the update card then downloads the next `.deb` or
`.rpm` and opens it in the system's installer, and points an Arch install to the
release page. `SHA256SUMS` lists every file's digest, signed like them. From a checkout:

```sh
PROFILE=release scripts/build.sh
scripts/install-desktop.sh        # launcher entry, rocketvibe:// links
```

Run that way, voice messages record through the system's GStreamer: the host needs
its Opus, Ogg and PulseAudio or PipeWire plugins (Fedora ships them with a desktop
install). Video plays through GStreamer too: H.264, the most common format, needs a
decoder Fedora does not install by default, `gstreamer1-plugin-openh264` (Cisco's
repository, enabled on Fedora Workstation) or `gstreamer1-plugin-libav` (RPM Fusion);
Debian and Ubuntu ship `gstreamer1.0-libav`. Without one, a video card says it cannot
play the format and offers another application. The spell check reads the system's
Hunspell dictionaries (`fr_FR`, `en_US`: the `hunspell-fr` and `hunspell-en`
packages); the AppImage, Windows and macOS packages carry their own
(`scripts/fetch-dictionaries.sh`).

## Headless smoke run

Logs in, opens a room, optionally sends a message, saves a screenshot and
quits, under Xvfb in the build image:

```sh
scripts/smoke.sh http://localhost:3000 alice alice-dev-2026 test-public /tmp/shot.png "hello"
```

## Tests

| Level | What | Command |
|---|---|---|
| Unit | Pure logic: normalisation, store SQL, diff, media URLs, avatar hash | `scripts/build.sh` |
| Integration | REST, DDP and the outbox against fake HTTP and WebSocket servers | `scripts/build.sh` |
| End-to-end | The real app, headless, against the seeded bench: sends, receives live, sees a deletion; checks the server stored the send once | `scripts/e2e.sh` |

Coverage (cargo-llvm-cov, in the build image):

```sh
scripts/coverage.sh          # unit + integration (~43% of lines: the UI is out of their reach)
scripts/coverage.sh --e2e    # plus an instrumented end-to-end run (~88%)
HTML=1 scripts/coverage.sh --e2e
```

## Layout

| Crate / module | Role |
|---|---|
| `rv-core::normalize` | Rocket.Chat documents to local rows |
| `rv-core::rest` | REST: 401 discrimination, 2FA, 429 back-off, timeouts |
| `rv-core::ddp` | Listen-only DDP actor: login resume, ref-counted subs, silence watchdog |
| `rv-core::store` | SQLite (rusqlite): `_updatedAt`-arbitrated upserts, cursors, outbox, change broadcast |
| `rv-core::sync`, `outbox`, `uploads` | Stream and REST into SQLite; optimistic send with delivery check; two-step file uploads |
| `rv-core::session` | Login, wiring, reconnection with back-off |
| `rv-core::diff`, `timeline` | List refresh as splices, so views keep their scroll position; author groups, day separators |
| `rv-core::markdown`, `parse`, `runs`, `emoji` | Message bodies from the server's `md` (or parsed locally) to Pango markup or styled runs; shortcodes |
| `rv-core::content`, `media`, `animation`, `player`, `x_syndication` | Quotes, files, link previews and X post cards (read from X on Rocket.Chat accounts), avatar and file URLs, GIF frames, the inline video player page |
| `rv-core::e2e` | End-to-end encrypted rooms: unlock, decrypt, encrypt messages and files |
| `rv-core::actions`, `commands`, `completion`, `compose` | Message actions, slash commands, `@`/`:` completion, formatting |
| `rv-core::rooms`, `info`, `account`, `live`, `notify`, `call`, `links`, `server`, `update`, `i18n` | Room list sections, room and profile details, my account, typing and presence, notifications, calls, `rocketvibe://` links, server probe, new versions, strings |
| `rv-gtk` | libadwaita UI; tokio runs the core, GLib owns the main thread |
| `rv-native` | Windows and macOS system notifications, badge, tray and dock, start at login, call and video player windows |
| `rv-ffi` | rv-core for Swift through UniFFI, for the SwiftUI app in `macos/` |

## Status

Login (password, TOTP, email code), several accounts, live room list and
messages, markdown, reactions, threads, typing indicator, files, voice
messages, calls, notifications, E2EE and server administration for administrators: the
feature list, and what is still
missing, is `brain/parity.md`.
