# DEC-20261218-d057b0 Vibez clients follow one ordered journal, reset from snapshots

**Kind** ADR

**Status** active

**Who** Proposed in RFC 0001, section 9.1, and implemented by an agent with the server bootstrap (commit 7a3fa5b4d); who approved it is not recorded.

**When** 2026-09-30

**What** The server keeps one ordered journal of room upserts, message upserts and room removals at the next `instance.position`; clients never read rooms or messages "as of now" but follow it with an opaque cursor (`GET /sync/changes`, at most 100 events or 1 MiB, invisible events skipped while the cursor advances), and an unknown or expired cursor answers 409 `sync_reset_required`, after which the client starts over from a paged snapshot immutable for 5 minutes.

**Why** One total order makes catch-up, live delivery and retries converge on the same state without per-room sync calls (the Rocket.Chat pain recorded in brain/architecture/rocket-chat-facts.md), and a snapshot taken from one repeatable view cannot mix two moments.

**Where** `apps/server/src/store.rs#next_position` `apps/server/src/store.rs#event` `apps/server/src/sync.rs#changes` `apps/server/src/sync.rs#cursor` `apps/server/src/snapshots.rs#begin` `apps/server/src/snapshots.rs#page`

**Tests** `apps/server/tests/server.rs` (sync_reset_required, sync/changes) `apps/server/tests/native_client.rs` (rust_snapshot_rejects_corrupted_or_incomplete_page_sequences)

**Evidence** docs/rfcs/0001-vibez-server.md sections 9.1 and 9.2; commits 7a3fa5b4d (store.rs, sync.rs) and 3e94a0cbd (snapshots.rs). brain/architecture/server.md, sections Sync and real time and Footguns.

**Revisit** When an instance outgrows polling (write contention on `instance.position`, socket count), or when per-room ordering becomes acceptable.

**Alternatives** Per-room history and sync endpoints like Rocket.Chat's `chat.syncMessages`; a pub/sub bus per room. Both were rejected in RFC 0001 for their ordering gaps and reconnection cost.

**Consequences** Every journaled write serialises on the `instance.position` row and sockets poll the journal every 250 ms, which suits a pilot and is the first thing to change for a large instance.
