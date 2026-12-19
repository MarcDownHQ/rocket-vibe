# DEC-20261218-2bb8d2 Rocket.Chat thread list: All and Following, no Unread

**Kind** Rule

**Status** active

**Who** unknown, recorded in 80c60fee1.

**When** 2026-10-10

**What** The Rocket.Chat thread list offers All and Following, fetched from chat.getThreadsList like the pinned and starred lists; following is stored locally (thread_followers from the root's replies) for the thread header.

**Why** No REST route reads one thread, and the only per-thread read is a DDP method this client does not call, so an Unread tab would never empty; the local database holds only roots already seen.

**Where** `apps/mobile/providers/rocketchat/actions.ts#listThreads`; `apps/desktop/crates/rv-core/src/actions.rs#threads`; `apps/desktop/crates/rv-core/src/actions.rs#follow_thread`. `apps/desktop/crates/rv-gtk/src/threads.rs`; `apps/mobile/app/threads.tsx`; `apps/mobile/ui/threadFollow.tsx`

**Tests** `apps/mobile/providers/rocketchat/actions.test.ts`; `apps/desktop/crates/rv-core/tests/actions.rs`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Thread followers e461adb79 (2026-10-10); probed on 8.5.1 on 2026-10-10 (brain/architecture/rocket-chat-facts.md).

**Revisit** If Rocket.Chat adds a REST route reading one thread.
