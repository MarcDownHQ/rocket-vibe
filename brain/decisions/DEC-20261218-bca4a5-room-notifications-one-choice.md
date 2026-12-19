# DEC-20261218-bca4a5 A room's notifications are one choice for every device

**Kind** Rule

**Status** active

**Who** unknown, recorded in 62e6b44da.

**When** 2026-10-10

**What** The apps offer one per-room notification level (default, all, mentions, nothing) and write desktop and push together; email stays the account's.

**Why** Muting a room means it everywhere, and two lists of four choices on a phone sheet ask a question few people have.

**Where** `apps/mobile/providers/rocketchat/actions.ts#roomNotifications`; `apps/desktop/crates/rv-core/src/actions.rs#room_notifications`. `apps/desktop/crates/rv-gtk/src/room_notifications.rs`; `apps/mobile/ui/roomNotifications.tsx`; `apps/desktop/macos/Sources/RocketVibe/Details.swift#RoomNotificationPicker`

**Tests** `apps/mobile/providers/rocketchat/actions.test.ts`; `apps/desktop/crates/rv-core/tests/actions.rs`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. rooms.saveNotification probed on 8.5.1 on 2026-10-10 (brain/architecture/rocket-chat-facts.md).

**Revisit** If people ask for different levels on desktop and phone.
