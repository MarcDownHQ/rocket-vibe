# Export chat

A conversation exported whole, in WhatsApp's own text format, like WhatsApp's "Export chat" (user request, 2026-12-05): "Without media" gives `WhatsApp Chat with <room>.txt`, "Include media" a `.zip` holding that text and the files at its root. **Complete or said to be partial** (user decision: "no 20k messages limit"): every app pages the room's history back to its first message, never through a cache window, and an export that cannot reach the start ends incomplete with its reason; the user keeps the file renamed `... (partial).txt|zip` or deletes it, never under the complete-looking name.

## Format

WhatsApp Android, 24-hour, day first, local time zone, UTF-8, `\n`, oldest first, no header: `DD/MM/YYYY, HH:MM - Author: text`, later lines of a message unprefixed; system lines without an author; `<KIND>-<YYYYMMDD>-WA<NNNN>.<ext> (file attached)` (IMG, VID, AUD, PTT, STK; a document keeps its own name; one counter per export in date order) or `<Media omitted>`, the caption on the next line; `This message was deleted`; `<Encrypted message>` when the app cannot decrypt. Thread replies inline by time; reactions and edit history left out. A Vibez message with several files gives one line per file, its text after the first. Four implementations share one golden vector, the engine's (`crates/rv-whatsapp/engine/src/export.rs` tests), matched byte for byte by mobile `lib/chatExport.ts`, rv-core `export.rs` and web `src/chat-export.ts`.

## History, per provider

- **Rocket.Chat**: `{channels|groups|im}.history?roomId=&count=100&inclusive=true&showThreadMessages=true&latest=`, stepping `latest` back to each page's oldest message (inclusive, so messages sharing that millisecond are not lost) until nothing new; `t: rm` rows as deleted; encrypted rooms decrypted when the key is unlocked. 429 waits, never ends the export.
- **Mattermost and kChat**: `/channels/<id>/posts?per_page=200&before=<post id>` without `collapsedThreads` (replies included) until empty.
- **Vibez**: the message pages by position until `has_more` is false, then every thread's replies. A private (MLS) room from what the device decrypts; complete only when the oldest readable message is the room's start (a heuristic: no API says what came before). Mobile refuses a private room for now ("cannot be exported from this device yet"); desktop needs it open.
- **Slack**: `conversations.history` by cursor plus `conversations.replies` per thread (desktop's `service.thread` keeps its own page cap). **Teams**: the conversation's next-page links; channel reply threads are not fetched separately.
- **WhatsApp**: the engine's `export` command (below). Everything else on the apps' side.

Errors other than a rate limit are retried 3 times, then the export ends incomplete (`history_unavailable`, refused, unreachable).

## WhatsApp: past the cache

The engine's cache keeps 20,000 messages (`MAX_CACHED`) and prunes after every history sync, so the export does not use it as its store. `export.rs` starts from the chat's cached messages, spools everything into a private `exports/<random>/` folder (id index in memory), then asks the phone for older history with `Client::fetch_message_history` (a PDO `HISTORY_SYNC_ON_DEMAND`, 50 messages per request, 10 s wait, WhatsApp's abprop defaults). The phone's answer is an ON_DEMAND history sync carrying the request id as `peer_data_request_session_id`: for a chat being exported it goes to the export only, never into the cache. It stops when the phone says nothing remains (complete), says more remains without access (`history_unavailable`), or stops answering (`phone_unreachable`, after 3 silent requests; the engine-wide failure budget is 10 per 2 h). Linked devices get about 3 years by default (`history_sync_on_demand_time_boundary_days_desktops` = 1095). Live messages, edits and deletes during the export are included. With media the engine downloads each file (its local copy first) and writes the zip itself (`archive.rs`, over the locked `flate2`); a file WhatsApp no longer serves becomes `<Media omitted>`, counted as `missing_media`.

Wire: command `export {id, chat, path, media}` (a directory path gets the standard name inside it), `export_cancel {id}`; frames `export_progress {id, messages, oldest_ts}` and exactly one `export_done {id, path, messages, complete, reason?, missing_media}`.

## Mobile

"Export chat" under "Media and files" in `app/room-info.tsx` and the DM `app/profile.tsx`; a native Alert (Without media / Include media, cancelable), then `app/export-chat.tsx`: messages read, the oldest date, a rate-limit note, Cancel (closing the sheet cancels and keeps nothing); a complete file goes to the share sheet. `ProviderActions.historyBefore(rid, type, cursor)` (`packages/provider-api/src/provider.ts`) in each provider; WhatsApp through `WhatsAppAccount.export` (`packages/provider-whatsapp`). The zip is written natively by the local Expo module `modules/archive` (Kotlin `java.util.zip`, off the JS thread; needs a dev-client rebuild); without it "Include media" is offered on WhatsApp only. The text goes out in 256 KB chunks with expo-file-system.

## Desktop

rv-core `export.rs` (formatter, the run, progress and cancel), `export/history.rs` (each provider's pages), `export/archive.rs` (stored or deflated entries, ZIP64); `NativeSession::export_page` for Vibez; WhatsApp's frames routed by export id in `whatsapp.rs` / `whatsapp_session.rs`. Files are written to a hidden sibling and renamed when whole; the history is held in memory before writing.

- **GTK** `rv-gtk/src/export.rs`: a button under "Media and files" in the room info dialogs and the DM profile, a save icon in a WhatsApp group's Media and files header; `gtk::FileDialog`; a progress dialog that cannot close while running: Escape, its close button, a backdrop click and Cancel all ask "Stop the export?", whose own backdrop means keep exporting (`widgets::close_on_backdrop` now sends any dialog a close attempt). At an incomplete end, closing keeps the partial file; only the button deletes.
- **SwiftUI** `RocketVibe/ChatExport.swift` over `RocketVibeKit/ChatExport.swift` and rv-ffi `export.rs`: header icon, room info and DM profile, `NSSavePanel`, the same stop question in `.modalOverlay`. Checked by the macOS CI build only.

## Web

`src/export-chat.ts` (choice, progress, download) over `src/chat-export.ts` (formatter, paging, the private-room start rule) and `src/zip.ts` (stored zip, ZIP64, checksums in `chat-export.worker.ts`); private rooms through `src/crypto/export.ts`. From room information, the DM profile card and the room header menu; a backdrop click on the progress dialog is Cancel. The archive is built in memory before the download. Browser test `tests/chat-export.mjs`.

## Sources

- [`crates/rv-whatsapp/engine/src/export.rs`](../../crates/rv-whatsapp/engine/src/export.rs)
- [`crates/rv-whatsapp/engine/src/archive.rs`](../../crates/rv-whatsapp/engine/src/archive.rs)
- [`crates/rv-whatsapp/engine/src/receive.rs`](../../crates/rv-whatsapp/engine/src/receive.rs)
- [`packages/provider-api/src/provider.ts`](../../packages/provider-api/src/provider.ts)
- [`packages/provider-whatsapp/src/index.ts`](../../packages/provider-whatsapp/src/index.ts)
- [`apps/mobile/lib/chatExport.ts`](../../apps/mobile/lib/chatExport.ts)
- [`apps/mobile/app/export-chat.tsx`](../../apps/mobile/app/export-chat.tsx)
- [`apps/mobile/modules/archive/`](../../apps/mobile/modules/archive)
- [`apps/desktop/crates/rv-core/src/export.rs`](../../apps/desktop/crates/rv-core/src/export.rs)
- [`apps/desktop/crates/rv-core/src/export/history.rs`](../../apps/desktop/crates/rv-core/src/export/history.rs)
- [`apps/desktop/crates/rv-gtk/src/export.rs`](../../apps/desktop/crates/rv-gtk/src/export.rs)
- [`apps/desktop/macos/Sources/RocketVibe/ChatExport.swift`](../../apps/desktop/macos/Sources/RocketVibe/ChatExport.swift)
- [`apps/web/src/export-chat.ts`](../../apps/web/src/export-chat.ts)
- [`apps/web/src/chat-export.ts`](../../apps/web/src/chat-export.ts)
