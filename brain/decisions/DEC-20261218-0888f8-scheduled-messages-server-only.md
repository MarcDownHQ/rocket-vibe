# DEC-20261218-0888f8 Scheduled messages are held by the Vibez server only

**Kind** Rule

**Status** active

**Who** unknown, implemented in e5b2ddb60 (desktop), 6fbe09f16 (mobile) and 4628c58bd (server); who asked for the feature is not recorded.

**When** 2026-10-11

**What** "Send later" exists only on a Vibez account whose server announces the `scheduled_messages` capability, which keeps the text and sends it for its author at `send_at` (one minute to 30 days ahead, 100 pending per account) whether or not an app runs; a retry or a worker dying after sending replays one operation id that becomes the message's, so it is never scheduled or sent twice, and each app shows the server's own list of pending and failed messages, read again when opened, after each change and every minute, letting the author cancel; Rocket.Chat and Mattermost accounts are not offered it.

**Why** Rocket.Chat 8.5 and Mattermost offer no scheduling route, and a message held by the app would only leave while the app runs on a device that may be off, breaking the promise of a set time; a retry after a lost answer must not duplicate the message.

**Where** `apps/server/src/scheduled.rs#schedule` `apps/server/src/scheduled.rs#drain` `crates/rv-protocol/src/scheduled.rs#MIN_DELAY_SECONDS` `crates/rv-protocol/src/scheduled.rs#MAX_DAYS` `crates/rv-protocol/src/scheduled.rs#MAX_PENDING` `apps/desktop/crates/rv-gtk/src/scheduled.rs` `apps/desktop/crates/rv-ffi/src/native_scheduled.rs` `apps/desktop/crates/rv-core/src/native/scheduled.rs#scheduled_supported` `apps/desktop/crates/rv-core/src/native/scheduled.rs#MAX_TEXT` `apps/desktop/crates/rv-core/src/native/scheduled.rs#accepted` `apps/mobile/lib/scheduled.ts#schedulable` `apps/mobile/app/scheduled-messages.tsx` `apps/mobile/app/send-later.tsx` `apps/mobile/ui/scheduled.ts#scheduledAvailable` `apps/web/src/scheduled.ts#acceptable` `apps/web/src/time-picker.ts#pickTimeDialog` `apps/desktop/macos/Sources/RocketVibe/Scheduled.swift` `apps/desktop/macos/Sources/RocketVibeKit/ScheduledModel.swift`

**Tests** `apps/server/src/scheduled.rs` (a_scheduled_message_is_sent_once_at_its_time_and_leaves_the_list, a_cancelled_one_never_goes_and_a_lost_room_fails_visibly) `apps/desktop/crates/rv-core/src/native/scheduled.rs` `apps/desktop/crates/rv-core/tests/native_scheduled.rs` `apps/mobile/lib/scheduled.test.ts` `apps/mobile/providers/vibez/scheduled.test.ts` `apps/web/tests/scheduled.test.ts` `apps/web/tests/scheduled.mjs`

**Evidence** brain/features/scheduled-messages.md (opening paragraph); the wire contract is `docs/protocol/SCHEDULED.md`, the table migration 0057_scheduled_messages.sql. Commits e5b2ddb60 (GTK and SwiftUI), 6fbe09f16 (mobile), 4628c58bd (server), 2026-10-11. No UI test.

**Revisit** If Rocket.Chat, Mattermost or another provider ships server-side scheduling the apps can call.
