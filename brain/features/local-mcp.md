# Local MCP control

## Desktop

An MCP host can launch `rocket-vibe-gtk --mcp` as a child and read or send chat messages without a display. The [desktop README](../../apps/desktop/README.md#local-mcp-control) has a configuration example. The app reads one JSON-RPC object per line, writes only replies to stdout and shuts sessions down at EOF. No listener or separate login service runs. The binary still needs its shared libraries and the user's unlocked keyring.

Start with `list_accounts`. The ID is the first 16 bytes of the SHA-256 digest of the desktop account key in lowercase hex. Account responses include the username, provider and server label. They omit credentials and full URLs. Set `--account ID` to expose just one account. A missing or inaccessible keyring can give an empty list.

| Tool | Arguments | Result |
|---|---|---|
| `list_accounts` | None | Saved accounts in scope. No session starts. |
| `list_rooms` | `account`, optional `query`, `since`, `until`, `offset`, `limit` | Rooms, latest activity first, filtered by name and by the date of the last activity, with `lastActivity`, unread counts, flags and a next offset. |
| `read_messages` | `account`, `room`, optional `since`, `until`, `cursor`, `limit` | One room's latest messages, or those of a range, thread replies included. |
| `list_messages` | `account`, `since`, optional `until`, `room`, `mine`, `cursor`, `limit` | The messages of a range in every room of the account, or in one. `mine` keeps what the account's user wrote. |
| `search_messages` | `account`, `room`, `query`, optional `limit` | Provider search restricted to the room, or a local substring search in WhatsApp. `more` says hits were cut at the limit. |
| `send_message` | `account`, `room`, `text` | Available only with `--allow-send`. Refuses a text over Rocket.Chat's length limit. Returns submission status and a local ID when available. |

Use the returned IDs verbatim. Limits default to 30 and range from 1 to 100. A provider may return fewer results. A room flagged encrypted can be listed but its messages and sending stay in the GUI. Linked WhatsApp chats use their normal on-device presentation. No chat tool unlocks keys, accepts login secrets, runs slash commands or uploads files.

### Beside the running app

Reads work whether the app is open or not. They open no session: nothing is marked read, no queued message is sent, no presence changes and no credential is saved. Each account has a reader working on an in-memory copy of the app's store, and only that copy is migrated. Two readers and the app can run together. They share the server's rate limit.

`send_message` needs every RocketVibe window of the profile closed. A GTK process holds a shared lock on `desktop.lock` in the data directory. The first send takes the exclusive lock, starts an ordinary session, which can update presence, rotate credentials and retry queued operations, and holds the lock until the MCP process exits. Older versions and SwiftUI do not participate. Keep the host running while a send is pending. Check the conversation before retrying an uncertain submission.

### Ranges and pages

`since` and `until` are both included. Each is an RFC 3339 instant with its offset, or a day such as `2026-12-01`, taken in the computer's time zone from its first to its last instant. `until` is now by default, pinned by the first page.

Follow `nextCursor` with the same arguments until it is null, even after a page without messages. A walk goes room by room, newest page first, and each page is in chronological order inside a room. Messages sharing an instant are neither skipped nor repeated between pages. A cursor used with other arguments is refused.

Each message has `room`, `roomName`, `author`, `authorId`, `timestampMs`, `time`, `text` and `threadId`. `read_messages` also shows the messages waiting in the app's outbox, marked by `outbox`.

### What could not be read

- `complete` is true only on the last page of a walk that read everything.
- `gaps` lists what is missing: a room, or none when it concerns them all, its bounds and a reason. An encrypted room, a room the server refuses and an unreachable server are gaps. When the server fails, the messages the app stored are given and the gap says so.
- `paused` with `retryAfterSeconds` means the server limits requests or is slow. The same walk goes on from `nextCursor`.
- `stale` on `list_rooms` means the room list is the computer's copy. `undatedRooms` counts the rooms a date filter had to leave out for lack of a date.

| Provider | Range | Limits |
|---|---|---|
| Rocket.Chat | Server, by date | About ten history requests a minute on a default server, so a wide range pauses. |
| Mattermost, kChat | Server, walked back from the newest page | A plan that hides old messages gives a gap. A join or leave notice may not move `lastActivity`. |
| Slack | Server, by date | Replies to threads begun before the range come only from followed threads, always said as a gap. A free plan's hidden history is a gap. |
| Teams | Server, walked back from the newest page, as it takes no date | A channel has no last activity date: `lastActivity` is null. |
| Vibez | Server, walked back from the newest page | Older threads as in Slack. A saved session the server refuses is renewed only by the app. |
| WhatsApp | What the app saved on this computer | A linked device has one connection, which the app holds, so older history cannot be fetched. Everything before the oldest saved message, and since the last save when it is over a minute old, is a gap. |

The [server decision](../decisions/DEC-20261220-3261e5-local-mcp.md) records limits and permissions, the [reading decision](../decisions/DEC-20261224-4a901c-mcp-history-reads.md) the design beside the app. Run `scripts/mcp-smoke.sh` after the desktop debug build to exercise the executable, beside a stand-in for the open app, against a fake Rocket.Chat service with a disposable Secret Service keyring and external networking disabled.

## UI testing

The [UI testing launcher](../../apps/desktop/README.md#isolated-gtk-testing) starts a separate debug app in the Fedora build image with Xvfb, a temporary profile, a new D-Bus session and a disposable keyring. It mounts just the binary and disables networking unless explicitly started with `--host-network`. Use a trusted host and test data. Connected UI actions can send as the test account, independently of the chat tool permissions.

The launcher sets `RV_MCP_UI=1` inside the container. Setting that internal switch on an ordinary desktop process would expose its current profile. The protocol is the same as for the chat tools. A worker handles standard streams and sends requests to the GTK main loop. Closing stdin quits the application.

| Tool | Effect |
|---|---|
| `ui_snapshot` | Returns up to 500 mapped controls in the active window. Labels include a parent control ID when available. Masked entries omit their values. New snapshots invalidate old IDs. |
| `ui_click` | Activates the widget identified by `id`. |
| `ui_fill` | Focuses an editable control and replaces its contents with `text`. |
| `ui_select` | Sets a dropdown's zero-based `index`. |
| `ui_screenshot` | Returns the active GTK window as MCP PNG image content. |

The tools act on GTK widgets directly. They do not inject system input, capture other applications or exercise physical key events. A disabled or detached target returns a tool error. The [UI decision](../decisions/DEC-20261220-5ccd27-mcp-ui.md) records limits and isolation.

With `RV_APP=gpui` the launcher drives the GPUI app instead, from outside it: [`serve.py`](../../apps/desktop/tests/ui/serve.py) reads what the app tells a screen reader and uses a mouse and a keyboard on the container's own screen. The tools are the same but for `ui_key`, which replaces `ui_select`; a click can use the right button, and a password's text is never read.

## Other clients

SwiftUI lacks this entry point. Mobile and web cannot be launched as desktop stdio child processes.

## Sources

- [UI tools](../../apps/desktop/crates/rv-gtk/src/mcp_ui.rs), [launcher](../../apps/desktop/scripts/mcp-ui.sh) and [offline test](../../apps/desktop/tests/mcp_ui.py), [GPUI check](../../apps/desktop/tests/ui/check_serve.py)
- [Entry point](../../apps/desktop/crates/rv-gtk/src/main.rs)
- [Protocol and tests](../../apps/desktop/crates/rv-desktop/src/mcp.rs)
- [Tool definitions and validation](../../apps/desktop/crates/rv-desktop/src/mcp/tools.rs)
- [Reader](../../apps/desktop/crates/rv-core/src/reader.rs), [its sources](../../apps/desktop/crates/rv-core/src/reader/source.rs), [the walk](../../apps/desktop/crates/rv-core/src/reader/walk.rs) and [their tests](../../apps/desktop/crates/rv-core/tests/reader.rs)
- [Session operations](../../apps/desktop/crates/rv-desktop/src/mcp/chat.rs)
- [Account lookup](../../apps/desktop/crates/rv-desktop/src/secrets.rs)
- [Session startup](../../apps/desktop/crates/rv-gtk/src/window.rs)
- [Smoke runner](../../apps/desktop/scripts/mcp-smoke.sh) and [fixture](../../apps/desktop/tests/mcp.py)
