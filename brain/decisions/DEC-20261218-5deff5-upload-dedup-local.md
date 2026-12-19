# DEC-20261218-5deff5 Upload deduplication is entirely local

**Kind** Rule

**Status** active

**Who** unknown; mobile implemented in acd17676b (audit workstream 7), desktop in 8fb77a6c4.

**When** 2026-07-29

**What** The file_id from rooms.media is persisted and an uncertain `rooms.mediaConfirm` is never replayed on its own: mobile asks SQLite before confirming again and refreshes that one room when SQLite is silent; desktop persists `uploads.confirm_started` before sending and, once delivery is uncertain, has queue passes look for the file in local messages and targeted room history, showing 'Checking delivery' (the bound on those checks is DEC-20261218-5f90b2), resends a confirm that never connected, and lets a recognized 4xx restore the normal Retry; failed uploads are not retried automatically.

**Why** Replaying rooms.mediaConfirm either posts a duplicate while answering 200 with the first message or answers invalid-file for a delivered file, and mediaConfirm refuses a client _id, so no server answer is usable; an empty history or a failed read does not prove the first request did not land.

**Where** `apps/mobile/lib/uploadQueue.ts` `apps/mobile/db/upserts.ts` `apps/desktop/crates/rv-core/src/uploads.rs#confirm_started` `apps/desktop/crates/rv-core/src/store.rs#confirm_started` `apps/mobile/providers/mattermost/uploads.ts#MmUploadQueue` `apps/desktop/crates/rv-core/src/uploads.rs#Uploads.confirm` `apps/desktop/crates/rv-core/src/uploads.rs#CONFIRM_CHECKS` `apps/desktop/crates/rv-core/src/uploads.rs#Delivery`

**Tests** `apps/mobile/lib/uploadQueue.test.ts` `apps/mobile/lib/upload.test.ts` `apps/desktop/crates/rv-core/tests/uploads.rs` (lost_confirm_and_stale_or_failed_history_never_post_twice, confirm_timeout_while_server_is_still_working_never_replays, a_definitive_confirm_refusal_can_be_explicitly_retried)

**Evidence** Moved from brain/decisions.md, sections 'Protocol' and 'Rocket.Chat attachment confirmations after an uncertain response'. Replays probed on the 8.5 bench on 2026-07-29 (brain/architecture/rocket-chat-facts.md); mobile acd17676b (2026-07-29); desktop 8fb77a6c4 (2026-10-12). Mobile still owes the desktop's delivery check (brain/parity.md).

**Revisit** If Rocket.Chat makes mediaConfirm idempotent, or when mobile adopts the desktop's delivery check.
