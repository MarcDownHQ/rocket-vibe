# DEC-20261218-1a5364 The Activity view is built from what the device stores

**Kind** Rule

**Status** active

**Who** unknown, implemented in bcdd1d025; who asked for the view is not recorded.

**When** 2026-10-13

**What** The Activity view lists, across every signed-in account, mentions of me, replies in threads I take part in and my messages others reacted to, newest first and one item per message, computed by one function from the messages each account's store already holds, then the rooms whose server-counted mentions the device holds no message for; it never asks a server, except that a Teams account adds its own server feed.

**Why** No common server feed exists across Rocket.Chat, Mattermost, kChat, Vibez and WhatsApp, and asking each room's server would cost a call per room against rate limits; the store already holds every message the device saw, answers instantly and offline, the unread-mention rooms admit what it does not hold, and one rule gives the same list on every app.

**Where** `apps/desktop/crates/rv-gtk/src/activity_view.rs` `apps/desktop/crates/rv-ffi/src/activity.rs` `apps/desktop/crates/rv-core/src/activity.rs#gather` `apps/desktop/crates/rv-core/src/native/store/activity.rs#activity_candidates` `apps/mobile/app/activity.tsx` `apps/mobile/ui/localSearch.ts` `apps/mobile/lib/activityFeed.ts#activityFeed` `apps/web/src/activity-feed.ts#mentionsMe` `apps/web/src/activity-feed.ts#ACTIVITY_SCAN` `apps/desktop/macos/Sources/RocketVibe/Activity.swift`

**Tests** `apps/desktop/crates/rv-core/src/activity.rs` (inline unit tests, run by `.github/workflows/desktop.yml`) `apps/mobile/lib/activityFeed.test.ts` `apps/web/tests/activity-feed.test.ts` `apps/web/tests/activity-feed.mjs`

**Evidence** Commit bcdd1d025 (2026-10-13, view on GTK and SwiftUI); f0c8ebd44 brain/features/activity.md "The rule (every app)". No dedicated integration test file exists.

**Revisit** If a provider's own activity or mentions feed becomes reachable, use it for the rooms the device has not stored.
