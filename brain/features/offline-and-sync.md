# Offline and sync

Both apps are local-first: the screens read a SQLite database per (server, account), and the network only ever writes into it. The WebSocket and REST both feed the same idempotent upserts, arbitrated by the server's `_updatedAt`; a cheap global catch-up covers every room in two requests, a per-room catch-up covers the open room, and an outbox makes sends survive crashes and outages.

Transport mechanics (sockets, backoff, liveness) are in [../architecture/mobile-transport.md](../architecture/mobile-transport.md) and [../architecture/desktop-core.md](../architecture/desktop-core.md); the server facts behind every choice here are in [../architecture/rocket-chat.md](../architecture/rocket-chat.md).

## Principles shared by both apps

- **The UI observes the store.** Nothing on screen waits for the network: the cache shows at once, offline included, and fresh data appears as rows change.
- **One write path, idempotent.** A stream event and a REST page that carry the same document produce the same upsert. Each upsert only applies if the incoming `_updatedAt` is at least the stored one, so a slow REST read never regresses a fresher stream event. An optimistic row carries `updated_at = 0`, so any server version overwrites it and it never overwrites a real one.
- **Cursors are server time.** Every catch-up cursor is the largest `_updatedAt` (or `_deletedAt`) actually ingested, never the local clock, and the SQL refuses to move a cursor backwards.
- **Two reads per connection.** One REST read starts immediately (what the user sees); a second one starts once the server has armed the DDP subscriptions (what guarantees no gap between the transports). Both apps wait for that signal, never for a delay.
- **Respect the rate limit.** `chat.syncMessages` handles one room per call and REST allows about 10 calls a minute, so neither app loops over all rooms.

## The layers of catch-up

| Layer | What it covers | Requests | When |
|---|---|---|---|
| Global | every room and subscription (names, previews, unread counts), plus departures via `remove[]` | `rooms.get?updatedSince=` and `subscriptions.get?updatedSince=` in parallel (no `updatedSince` the first time: full load) | each connection |
| History | the latest 50 messages of a room; also where that room's cursor is born | `channels.history` / `groups.history` / `im.history`, `inclusive=true` | opening a room, paging back |
| Per room | edits and deletions since the room's cursor, which history cannot see (a deleted message is simply absent from a page) | `chat.syncMessages` cursor mode: `type=UPDATED` then `type=DELETED`, 50 per page, 2 pages per type per pass | open room, conditions below |
| Reconciliation | rooms deleted or left while nothing listened | full `subscriptions.get`, purge what is absent | once per session |

A first page can be empty even when the local cache holds confirmed sends. If a cursor is missing, Rocket.Chat catch-up starts at the oldest positive `updated_at` in that room, excluding pending sends. With neither a cursor nor a confirmed message it skips the request. The first deletion pass reads the server immediately. Its `messages-deleted-v2` cursor replaces the previous one, which could skip a deletion by starting at a newer history page. The new pass only removes IDs the server reports as deleted. A pass that hits the two-page limit resumes at the server’s `next`. The last page advances to the largest ingested timestamp or keeps the starting point if empty.

Reconciliation ignores an empty list (an active account always has subscriptions; empty means an abnormal answer) and deletes the room with everything attached: messages, subscription, pending sends and uploads, cursors, and on mobile its drafts too.

## Mobile

**Engine.** `SyncEngine` (sync engine, `packages/provider-api/src/sync.ts`) writes neutral rows through a `Store` interface; the Rocket.Chat specifics (stream payload shapes, `removed` actions that carry only a subscription `_id`) live in `RcTranslator` (`apps/mobile/providers/rocketchat/translator.ts`). REST batches are ingested in one transaction, so a page of 50 messages is one commit and one change notification for the live queries. E2EE messages are decrypted during ingestion when the room key is available, otherwise kept as `encrypted_raw` for a pass at unlock (see [../architecture/e2ee.md](../architecture/e2ee.md)). Schema, upserts and the write queue are in [../architecture/mobile-data.md](../architecture/mobile-data.md).

**Write queue.** `expo-sqlite` transactions are per connection and not re-entrant, so every writer on one connection shares a single `WriteQueue` (write queue, `apps/mobile/db/writeQueue.ts`) created by `openDatabase`. Two interleaved batches used to die with "cannot rollback - no transaction is active".

Rocket.Chat refreshes the account profile (`me`) once per connection attempt alongside the first delta. Both delta reads can finish and the global sync indicator can clear while the profile is pending. A superseded attempt cannot save a late profile.

**Connection sequence** (`apps/mobile/ui/sync.tsx`, `catchUpAll`): the global catch-up, then a fire-and-forget `catchUpRoom` for the room on top of the open-rooms stack (`apps/mobile/ui/openRooms.ts`; a stack because navigation can push two room screens). After the first read: flush the outbox and the upload queue, load presence, and once per session sync custom emoji, register the push token, reconcile rooms and apply retention. Finally `generation` is bumped, which re-runs the open effect of any screen whose initial load failed offline.

**Opening a room** (`apps/mobile/app/room/[rid].tsx`) does two independent things:

1. Per-room catch-up, **skipped** when `roomCovered(rid, generation)` says the room stayed subscribed since its last visit.
2. History, **skipped** when `roomLoadedUnder(rid, generation)` says it was already loaded under this connection generation (`apps/mobile/ui/loadedRooms.ts`). The test is causal, not a timer: any reconnection bumps `generation` and invalidates both caches, because the gap can then be any size.

**Hot rooms** (`apps/mobile/ui/hotRooms.ts`). Mobile subscribes to a room's streams (`stream-room-messages/<rid>`, `deleteMessage`, `deleteMessageBulk`, `user-activity`) only while its screen is mounted. Leaving used to release them, so reopening needed a `chat.syncMessages` that takes 3 s on a big room to report nothing. Instead, the screen hands its release functions to `keepWarm` on unmount: the three most recently left rooms stay subscribed (LRU), which costs no extra `sub` since DDP subscriptions are ref-counted. A room evicted from the LRU becomes a room to catch up again. A session token (`apps/mobile/ui/sessionToken.ts`) stops a screen unmounting after logout from repopulating these caches for the next session.

**Serialised room passes** (`catchUpRoom` in `apps/mobile/lib/catchUp.ts`). The connection sequence and the room screen's open effect both request a pass for the same room at each reconnection. One pass at a time per room: a request arriving before the running pass has read its cursor merges into it; one arriving after gets its own pass chained behind (nearly empty, about 92 bytes). That keeps the guaranteeing second read without doubling calls. A merged pass aborts only when every requester has given up.

**Legacy fallback.** If the server rejects cursor mode on the first page (400, or no `cursor` in the answer, i.e. before 7.5), `catchUpByDate` uses `lastUpdate=`, clamped to 24 h, and re-anchors the cursor on the newest local message when the unbounded request times out.

**Outbox** (`OutboxEngine`, `apps/mobile/lib/outbox.ts`, table `outbox`). The message `_id` (24 hex characters) is generated client-side; the optimistic row and the outbox row are written before any network call. Passes run in order, one at a time, and a pass requested mid-flush runs right after. Unreachable (`status 0`): the row stays `pending` (pending) for the next trigger. Any other error: `chat.getMessage` decides. Found means delivered (ingest it, drop the row), absent means `failed` (retry offered in the UI), and a network error, 429 or 5xx means unknown (row stays pending, pass stops). The automatic replay lists `pending` rows only: a failed row goes out again only through the user's "Retry" (`OutboxEngine.retry`, `REARM_OUTBOX`), so refused messages cost no requests on later passes. In an encrypted room the text is encrypted only when leaving, and a locked room makes the row wait instead of failing. File sends use a separate queue with the same spirit (`uploads`, `apps/mobile/lib/uploadQueue.ts`); see [uploads.md](uploads.md).

**Retention.** Once per session, after catch-up, `applyRetention` keeps the 500 newest messages per room (`MESSAGES_KEPT_PER_ROOM` in `apps/mobile/db/store.ts`), sparing optimistic rows and thread roots still referenced. The app re-downloads anything older when paging back. The desktop does the same at the end of `Session::once_per_session` (after the global catch-up and the reconciliation), `Writer::apply_retention(MESSAGES_KEPT_PER_ROOM)` in `rv-core/src/store.rs`, for Rocket.Chat and Mattermost accounts; a native Vibez session keeps its own store.

**Reconciliation race.** `reconcileRooms` snapshots the known rids before the request and only purges rooms in that snapshot, so a DM created by the stream during the round trip is not deleted.

**Background.** The socket closes on background and push takes over, unless a Teams or WhatsApp call runs over it (DEC-20261231-3fd300); on return, the full connection setup runs again. Presence is never persisted and is cleared when the socket drops.

Mobile's optimistic message and outbox entry commit together through `enqueueMessage`; a failed queue write rolls back both. Mattermost on mobile and desktop persists `props.rocket_vibe_client_id` for text sends (not kChat, which refuses unknown `props` keys with 422). Only its exact marker with the account/channel confirms delivery. Unmarked text matches (legacy posts, and every post on kChat, so a kChat send whose answer was lost always ends uncertain) and a history page that does not cover the send's time remain visible as failed until explicit retry.

## Desktop

**Store** (`apps/desktop/crates/rv-core/src/store.rs`). One SQLite file per (server, account), WAL mode, one connection behind a mutex. Every write goes through `Store::write`, one transaction that broadcasts a single `Change` (rooms touched, rids touched) after commit, or rolls back whole without panicking when a statement fails; the GTK and SwiftUI views refresh from it. Tables: `rooms`, `subscriptions`, `messages`, `outbox`, `cursors`, plus `drafts` and `uploads` from the append-only migration list. Upserts use the same `updated_at >=` guard and the same `COALESCE` care for fields partial documents omit.

**Engine** (`apps/desktop/crates/rv-core/src/sync.rs`). `SyncEngine::apply_event` routes stream events; `catch_up_global`, `load_history`, `catch_up_room` and `reconcile_rooms` mirror the mobile layers, with the same page sizes and cursor rules.

**Streams.** Unlike mobile, desktop subscribes to `stream-room-messages/__my_messages__` at session start, so new messages and edits of every room land in SQLite without opening it, and the notifier sees them. Deletions and typing are subscribed for the open room only, and moved when the room changes (`Session::open_room` in `apps/desktop/crates/rv-core/src/session.rs`). A prune that names no message makes both apps read the room's deletions again.

**Connection sequence** (`Session::catch_up`): at start, a catch-up runs immediately without waiting for the socket; each `Authenticated` event runs another after `subscriptions_armed()`. A catch-up does the global delta, then (if it succeeded) flushes the outbox and the upload queue, loads presence, runs the once-per-session work (custom emoji, `me` for the notification preference, reconciliation), and for the current room reloads its latest history page and runs `catch_up_room`.

**Opening a room** loads the latest history page. Rocket.Chat checks deletions on every visit because the global stream only covers new messages and edits. The desktop `synced` set skips repeat edit checks until the next authentication. Mattermost and kChat check both kinds of change on every visit. Their first catch-up includes messages cached before the latest history page.

**Reconnection** (`Session::listen`): on `Lost`, wait `1 s << min(attempt, 5)` capped at 30 s plus up to 1 s jitter, then reopen; `Authenticated` resets the attempt count. The connection status button calls `reconnect_now` (`apps/desktop/crates/rv-gtk/src/chat.rs`, `reconnectNow` in the SwiftUI `AppModel`). There is no background suspension: the socket stays open while the app runs.

**Outbox** (`apps/desktop/crates/rv-core/src/outbox.rs`) follows the mobile design: client `_id`, optimistic row at `updated_at = 0`, ordered re-entrant passes, `chat.getMessage` with three verdicts (`Delivered::Yes`, `No`, `Unknown` on network error, 429 or 5xx), encryption at departure. Failed rows return to pending on `retry`; deleting one discards it locally (`Outbox::discard`, called first by `Session::delete`), the server never having had it. On Teams an explicit retry looks for the message before posting again, on both apps (DEC-20261223-e95307). Uploads interrupted mid-send are put back to pending when the queue starts (`rearm_sending_uploads`).

**Session death.** A rejected token on the current session emits `SessionEvent::Expired`; the GTK window and the SwiftUI app (through `rv-ffi`) go back to login.

## Web

The browser client keeps its model in memory (`Model` in `apps/web/src/store.ts`) and persists it as one `cache` snapshot per account in IndexedDB ([web-client architecture](../architecture/web-client.md)). **Retention**: once per session (`App.retentionDue`, set by `activate`), after the catch-up of `App.reconnect` (snapshot or `sync/changes` pages, then the withdrawn rooms forgotten) and before the snapshot is written, `Model.retain(MESSAGES_KEPT_PER_ROOM)` keeps each room's 500 newest messages (by `created_at`, then position and id, replies counted as on desktop) in memory and so in the cache. Like the native apps it spares a thread root still answered by a kept reply; it also spares every message of the room on screen, since the web timeline reads the model directly. Pinned and starred lists are read from the server (`/pins`, `/stars`), and unsent messages live in the `outbox` store, so neither depends on the model. Older messages come back when the history is paged. Unit tests `tests/retention.test.ts`. **Interrupted sign-out**: kept in the `logouts` store and replayed at the next start, on the `online` event or when the socket opens ([login-and-servers](login-and-servers.md#web)).

## Parity and known differences

| Aspect | Mobile | Desktop |
|---|---|---|
| Live coverage | open room plus 3 hot rooms | every room via `__my_messages__`; deletions open room only |
| Room catch-up skip | `generation` plus hot-room LRU | Rocket.Chat skips repeat edit checks on the same connection and always checks deletions |
| History reload on reopen | skipped under the same `generation` | always |
| Retention | 500 per room, once per session | 500 per room, once per session |
| Reconciliation snapshot before the request | yes | yes (`Store::room_snapshot` captures known room and subscription IDs) |
| Background | socket closed, driver suspended, push | socket kept |
| Logout interrupted offline | queued and replayed at next start | Rocket.Chat, Mattermost and kChat replay at next start through a keychain marker; failed native revocation keeps the account signed in |

Desktop applies this rule to Rocket.Chat, Mattermost including kChat, Slack and Teams. A room added while the provider fetches membership retains its local messages and queued sends.

## Sources

- [`apps/web/src/store.ts`](../../apps/web/src/store.ts)
- [`apps/web/src/app.ts`](../../apps/web/src/app.ts)
- [`apps/web/tests/retention.test.ts`](../../apps/web/tests/retention.test.ts)
- [`packages/provider-api/src/sync.ts`](../../packages/provider-api/src/sync.ts)
- [`apps/mobile/lib/catchUp.ts`](../../apps/mobile/lib/catchUp.ts)
- [`apps/mobile/lib/connectionSetup.ts`](../../apps/mobile/lib/connectionSetup.ts)
- [`apps/mobile/lib/outbox.ts`](../../apps/mobile/lib/outbox.ts)
- [`apps/mobile/lib/uploadQueue.ts`](../../apps/mobile/lib/uploadQueue.ts)
- [`apps/mobile/providers/rocketchat/index.ts`](../../apps/mobile/providers/rocketchat/index.ts)
- [`apps/mobile/providers/rocketchat/history.ts`](../../apps/mobile/providers/rocketchat/history.ts)
- [`apps/mobile/providers/rocketchat/translator.ts`](../../apps/mobile/providers/rocketchat/translator.ts)
- [`apps/mobile/db/store.ts`](../../apps/mobile/db/store.ts)
- [`apps/mobile/db/upserts.ts`](../../apps/mobile/db/upserts.ts)
- [`apps/mobile/db/schema.ts`](../../apps/mobile/db/schema.ts)
- [`apps/mobile/db/writeQueue.ts`](../../apps/mobile/db/writeQueue.ts)
- [`apps/mobile/ui/sync.tsx`](../../apps/mobile/ui/sync.tsx)
- [`apps/mobile/ui/hotRooms.ts`](../../apps/mobile/ui/hotRooms.ts)
- [`apps/mobile/ui/loadedRooms.ts`](../../apps/mobile/ui/loadedRooms.ts)
- [`apps/mobile/ui/openRooms.ts`](../../apps/mobile/ui/openRooms.ts)
- [`apps/mobile/ui/sessionToken.ts`](../../apps/mobile/ui/sessionToken.ts)
- apps/mobile/app/room/[rid].tsx
- [`apps/desktop/crates/rv-core/src/store.rs`](../../apps/desktop/crates/rv-core/src/store.rs)
- [`apps/desktop/crates/rv-core/src/sync.rs`](../../apps/desktop/crates/rv-core/src/sync.rs)
- [`apps/desktop/crates/rv-core/src/outbox.rs`](../../apps/desktop/crates/rv-core/src/outbox.rs)
- [`apps/desktop/crates/rv-core/src/uploads.rs`](../../apps/desktop/crates/rv-core/src/uploads.rs)
- [`crates/rv-provider/src/live.rs`](../../crates/rv-provider/src/live.rs)
- [`apps/desktop/crates/rv-core/src/session.rs`](../../apps/desktop/crates/rv-core/src/session.rs)
- [`apps/desktop/crates/rv-gtk/src/chat.rs`](../../apps/desktop/crates/rv-gtk/src/chat.rs)
- [`apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift)
- [`brain/architecture/rocket-chat-facts.md`](../architecture/rocket-chat-facts.md)
