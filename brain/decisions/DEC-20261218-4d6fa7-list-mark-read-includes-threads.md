# DEC-20261218-4d6fa7 Mark as read from the list reads the threads too

**Kind** Rule

**Status** active

**Who** unknown, recorded in 62e6b44da.

**When** 2026-10-10

**What** The room list's Mark as read sends subscriptions.read with readThreads true; opening a room still reads it without.

**Why** A plain read leaves the room in alert while it has unread threads, and the list offers no way to read those threads one by one.

**Where** `apps/mobile/providers/rocketchat/actions.ts#markAllRead`; `apps/desktop/crates/rv-core/src/actions.rs#mark_read`.

**Tests** `apps/mobile/providers/rocketchat/actions.test.ts`; `apps/desktop/crates/rv-core/tests/actions.rs`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Probed on 8.5.1 on 2026-10-10 (brain/architecture/rocket-chat-facts.md).

**Revisit** If Rocket.Chat adds a per-thread REST read.
