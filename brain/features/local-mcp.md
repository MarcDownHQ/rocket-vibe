# Local MCP control

## Desktop

An MCP host can launch `rocket-vibe-gtk --mcp` as a child and drive chat sessions without a display. The [desktop README](../../apps/desktop/README.md#local-mcp-control) has a configuration example. The app reads one JSON-RPC object per line, writes only replies to stdout and shuts sessions down at EOF. No listener or separate login service runs. The binary still needs its shared libraries and the user's unlocked keyring.

Start with `list_accounts`. The ID is the first 16 bytes of the SHA-256 digest of the desktop account key in lowercase hex. Account responses include the username, provider and server label. They omit credentials and full URLs. Set `--account ID` to expose just one account. A missing or inaccessible keyring can give an empty list.

| Tool | Arguments | Result |
|---|---|---|
| `list_accounts` | None | Saved accounts in scope. No session starts. |
| `list_rooms` | `account`, optional `query`, `offset`, `limit` | Rooms filtered by name, unread counts, flags and a next offset. |
| `read_messages` | `account`, `room`, optional `limit` | Recent timeline entries in chronological order. Does not issue a mark-read request. |
| `search_messages` | `account`, `room`, `query`, optional `limit` | Provider search restricted to the room, or a local substring search in WhatsApp. |
| `send_message` | `account`, `room`, `text` | Available only with `--allow-send`. Refuses a text over Rocket.Chat's length limit. Returns submission status and a local ID when available. |

Use the returned IDs verbatim. Limits default to 30 and range from 1 to 100. A provider may return fewer results. A room flagged encrypted can be listed but its messages and sending stay in the GUI. Linked WhatsApp chats use their normal on-device presentation. No chat tool unlocks keys, accepts login secrets, runs slash commands or uploads files.

Close other desktop clients first. A room operation starts the selected account through the ordinary session startup. A GTK process holds a shared lock on `desktop.lock` in the data directory. MCP takes the exclusive lock when the first account is used and holds it until exit. Older versions and SwiftUI do not participate. Normal synchronization can update presence, rotate credentials and retry existing queued operations. Keep the host running while a send is pending. Check the conversation before retrying an uncertain submission.

The [decision](../decisions/DEC-20261220-3261e5-local-mcp.md) records limits and permissions. Run `scripts/mcp-smoke.sh` after the desktop debug build to exercise the executable against a fake Rocket.Chat service with a disposable Secret Service keyring and external networking disabled.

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

## Other clients

SwiftUI lacks this entry point. Mobile and web cannot be launched as desktop stdio child processes.

## Sources

- [UI tools](../../apps/desktop/crates/rv-gtk/src/mcp/ui.rs), [launcher](../../apps/desktop/scripts/mcp-ui.sh) and [offline test](../../apps/desktop/tests/mcp_ui.py)
- [Entry point](../../apps/desktop/crates/rv-gtk/src/main.rs)
- [Protocol and tests](../../apps/desktop/crates/rv-gtk/src/mcp.rs)
- [Tool definitions and validation](../../apps/desktop/crates/rv-gtk/src/mcp/tools.rs)
- [Session operations](../../apps/desktop/crates/rv-gtk/src/mcp/chat.rs)
- [Account lookup](../../apps/desktop/crates/rv-gtk/src/secrets.rs)
- [Session startup](../../apps/desktop/crates/rv-gtk/src/window.rs)
- [Smoke runner](../../apps/desktop/scripts/mcp-smoke.sh) and [fixture](../../apps/desktop/tests/mcp.py)
