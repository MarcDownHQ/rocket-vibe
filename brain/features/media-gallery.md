# Media and files

A room's gallery, like WhatsApp's "Media, links and docs" (user request, 2026-12-05): two tabs, **Media** (images and videos, a grid of square tiles, newest first) and **Files** (audio and documents, a row with name, size, author and day). Pages load as the list scrolls; a short tab reads a few more pages on its own, then waits for the scroll or a "Show more" (REST is rate-limited on Rocket.Chat). Empty and failed tabs say so, with Retry.

Opening reuses the timeline: an image opens the timeline's image viewer, a video its player, a file the attachment's own open, save or share path. Nothing is cached apart from what the attachment layer already keeps.

Reached from the room information and from the person's profile when it is opened from a DM (WhatsApp's model: the name in a DM, then their media), on every provider. Links are not listed.

## Sources of the list

One shape everywhere: `RoomFile {id, messageId, name, mime, kind (image, video, audio, file), size, ts, author, source}` and a page `{files, next}`, `next` null at the end. `source` is the attachment path the app's media layer already loads, so a tile or row opens exactly as the same attachment does in the timeline.

- **Rocket.Chat**: `{channels|groups|im}.files?roomId=&count=50&offset=&sort={"uploadedAt":-1}`, the route by room type, the cursor an offset; unfinished uploads skipped. The listing names no message, so `messageId` is null. An encrypted room reads the stored messages instead (the server's copies are ciphertext).
- **Mattermost and kChat**: no per-channel route; `POST teams/<team>/files/search {terms: "in:<channel name>", page, per_page: 60}`, pages until one comes back empty, other channels' and deleted files dropped; a thumbnail (`/files/<id>/thumbnail`) only for an image that has one. A refusal (kChat not probed) falls back to the stored messages.
- **Vibez**: `GET /api/v1/rooms/{room}/files?before=<position>&limit=` behind the capability `room_files` (`apps/server/src/search.rs` `files`): the room's live, non-system messages whose `files` is not empty, newest first, as a `SearchPage`; 404 for a non-member. Encrypted (MLS) rooms' files are never on the server: the apps read them from the room's decrypted messages, as does a server without `room_files`.
- **WhatsApp, Slack, Teams**: the room's stored messages, every attachment of every live message (quotes, cards, previews and stickers left out). WhatsApp's list is therefore as complete as the history synced to the device.

## Mobile

`app/room-media.tsx`, a page with the two tabs (3-column grid; audio rows play inline). `ProviderActions.roomFiles?(rid, cursor)` (`packages/provider-api/src/provider.ts`), implemented in `providers/rocketchat/files.ts`, `providers/mattermost/files.ts` and `providers/vibez/roomFiles.ts`; a provider throws `ROOM_FILES_UNAVAILABLE` when the server refuses, and the screen then derives the items from the stored messages (`lib/roomFiles.ts`), as it does for providers without `roomFiles`. Up to 3 automatic pages, then "Load more". Rows in `app/room-info.tsx` and in `app/profile.tsx` when it carries the `dm` rid.

## Desktop

rv-core `room_files.rs` (the shape and the local derivation, capped at the newest 5000 stored messages of the room), `Chat::room_files(rid, cursor)` in `provider.rs`, with the server listings in `rocketchat/actions.rs`, `mattermost/actions.rs` and `native.rs`, and WhatsApp's from the session snapshot (`whatsapp_session.rs`). A Vibez private room answers `private_room`: the UI lists what its open private view holds (`room_files::of_rows`).

- **GTK** `rv-gtk/src/gallery.rs`: an `adw::Dialog` with a view switcher, a `FlowBox` grid and a list of the timeline's own file cards, closing on a backdrop click. A "Media and files" button in the room information dialog (Vibez's too) and in the profile opened from a DM; a WhatsApp group's header opens it directly.
- **SwiftUI** `RocketVibe/RoomFiles.swift` over `RocketVibeKit/RoomFiles.swift` and the rv-ffi `room_files` exports (Rocket.Chat chat, Vibez session, WhatsApp chat), in a `.modalOverlay`; a room header toolbar button, plus room info and the DM profile. Checked by the macOS CI build only.

## Web

`src/media-gallery.ts` over `src/room-files.ts` (mapping, paging, source choice): from room information, from the profile card opened in a DM header, and from the room header's context menu (now offered for every room). Encrypted rooms list the messages the open conversation has decrypted. SVG goes to Files, never shown inline. Browser test `tests/media-gallery.mjs`.

## Sources

- [`packages/provider-api/src/provider.ts`](../../packages/provider-api/src/provider.ts)
- [`apps/mobile/app/room-media.tsx`](../../apps/mobile/app/room-media.tsx)
- [`apps/mobile/lib/roomFiles.ts`](../../apps/mobile/lib/roomFiles.ts)
- [`apps/mobile/providers/rocketchat/files.ts`](../../apps/mobile/providers/rocketchat/files.ts)
- [`apps/mobile/providers/mattermost/files.ts`](../../apps/mobile/providers/mattermost/files.ts)
- [`apps/mobile/providers/vibez/roomFiles.ts`](../../apps/mobile/providers/vibez/roomFiles.ts)
- [`apps/desktop/crates/rv-core/src/room_files.rs`](../../apps/desktop/crates/rv-core/src/room_files.rs)
- [`apps/desktop/crates/rv-core/src/provider.rs`](../../apps/desktop/crates/rv-core/src/provider.rs)
- [`apps/desktop/crates/rv-gtk/src/gallery.rs`](../../apps/desktop/crates/rv-gtk/src/gallery.rs)
- [`apps/desktop/macos/Sources/RocketVibe/RoomFiles.swift`](../../apps/desktop/macos/Sources/RocketVibe/RoomFiles.swift)
- [`apps/desktop/macos/Sources/RocketVibeKit/RoomFiles.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/RoomFiles.swift)
- [`apps/web/src/media-gallery.ts`](../../apps/web/src/media-gallery.ts)
- [`apps/web/src/room-files.ts`](../../apps/web/src/room-files.ts)
- [`apps/server/src/search.rs`](../../apps/server/src/search.rs)
- [`crates/rv-protocol/src/search.rs`](../../crates/rv-protocol/src/search.rs)
