# DEC-20261226-471e4c Desktop room parity

**Kind** Rule

**Status** active

**Who** The maintainer requested the desktop parity fixes. The implementing agent chose the matching rules and platform fallbacks.

**When** 2026-12-26

**What** Limit reconciliation to rooms known before the fetch. Refresh direct photos and unlocked tiles, respect Rocket.Chat real names and offer local game reminders. Use the Linux notification service for previews and actions. Show Slack reply links and profile status, and locate Teams hits only on a unique stored match.

**Why** Concurrent membership changes must preserve queued work. The desktop clients already have the message, profile and local reminder data. Uncertain search matches and stale notifications must never select an unrelated message.

**Where** `apps/desktop/crates/rv-ffi/src/lib.rs`, `apps/desktop/crates/rv-ffi/src/model.rs`, `apps/desktop/macos/Sources/RocketVibe/Media.swift`, `apps/desktop/crates/rv-core/src/mattermost/sync.rs`, `apps/desktop/crates/rv-core/src/media.rs`, `apps/desktop/crates/rv-core/src/notify.rs`, `apps/desktop/crates/rv-core/src/reminders.rs`, `apps/desktop/crates/rv-core/src/session.rs`, `apps/desktop/crates/rv-core/src/slack/sync.rs`, `apps/desktop/crates/rv-core/src/store.rs`, `apps/desktop/crates/rv-core/src/sync.rs`, `apps/desktop/crates/rv-core/src/teams/sync.rs`, `apps/desktop/crates/rv-desktop/src/notifications/pictures.rs`, `apps/desktop/crates/rv-gpui/src/chat_view.rs`, `apps/desktop/crates/rv-gpui/src/details/profile.rs`, `apps/desktop/crates/rv-gpui/src/notifier.rs`, `apps/desktop/crates/rv-gpui/src/notifier/desktop.rs`, `apps/desktop/crates/rv-gpui/src/reminders.rs`, `apps/desktop/crates/rv-gpui/src/room_picker.rs`, `apps/desktop/crates/rv-gpui/src/room_row.rs`, `apps/desktop/crates/rv-gpui/src/social_card.rs`, `apps/desktop/crates/rv-gtk/src/chat.rs`, `apps/desktop/crates/rv-gtk/src/details.rs`, `apps/desktop/crates/rv-gtk/src/notifier.rs`, `apps/desktop/crates/rv-gtk/src/rows.rs`, `apps/desktop/crates/rv-gtk/src/social.rs`, `apps/desktop/crates/rv-gtk/src/switcher.rs`, `apps/desktop/crates/rv-native/src/lib.rs`, `crates/rv-slack/src/directory.rs`, `crates/rv-slack/src/translate.rs`, `docs/protocol/rocketchat-inventory.json`, `docs/protocol/rocketchat-inventory.md`.

**Tests** `apps/desktop/crates/rv-ffi/src/model.rs`, `apps/desktop/crates/rv-core/src/notify.rs`, `apps/desktop/crates/rv-core/src/reminders.rs`, `apps/desktop/crates/rv-core/src/store.rs`, `apps/desktop/crates/rv-core/src/teams/sync.rs`, `apps/desktop/crates/rv-core/tests/sync.rs`, `apps/desktop/crates/rv-desktop/src/notifications/pictures.rs`, `apps/desktop/crates/rv-gpui/src/notifier/desktop/tests.rs`, `apps/desktop/crates/rv-gpui/src/reminders.rs`, `apps/desktop/crates/rv-native/src/lib.rs`, `apps/desktop/tests/ui/check_sharing.py`, `crates/rv-slack/src/directory.rs`, `crates/rv-slack/src/translate.rs`.

**Evidence** The sync integration test adds a room while the server is replying. Store, provider and notification tests cover display settings, expiry, ambiguous hits and stale targets. The desktop sharing scenario covers the game card.

**Revisit** Revisit if Teams supplies a chat message ID in search, Slack changes permalink handling or Rocket.Chat supplies an ordered list of identities.
