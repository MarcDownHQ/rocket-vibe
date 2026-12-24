# DEC-20261224-502416 A Vibez room's badge leaves out its threads

**Kind** Rule

**Status** active

**Who** The maintainer required that threads stop counting in the conversation's unread (2026-12-24); an agent chose the follow on a mention and the migration.

**When** 2026-12-24

**What** On a Vibez server a room's badge shows `unread_roots`, and `mentions` and `group_mentions` count its own messages only. Replies count in the account's Threads. A direct mention in a reply makes its reader follow the thread unless they already chose, so it is always listed there; `@all` and `@here` do not. A reply also sent to the room stays read with its thread. `unread_replies` keeps its meaning on the wire. Migration 0073 follows the threads of still unread mentions and gives every read state a new revision.

**Why** Opening a room reads its messages, not its threads, so a count holding both could not reach zero there, and the same reply was counted twice, in the room and in Threads. Without the follow, a mention in a thread its reader never joined would show nowhere. Clients refuse two different counts under one revision.

**Where** `apps/server/src/room_reads.rs#state` `apps/server/src/threads.rs#take_part` `apps/server/migrations/0073_thread_mention_follows.sql` `apps/desktop/crates/rv-core/src/native/read_presentation.rs#badges` `apps/mobile/providers/vibez/readStates.ts#readBadges` `apps/web/src/unread.ts`

**Tests** `apps/server/src/threads.rs` `apps/server/tests/room_reads.rs` `apps/desktop/crates/rv-core/src/native/read_presentation.rs` `apps/mobile/providers/vibez/readIntents.test.ts` `apps/web/tests/unread.test.ts` `apps/web/tests/reads.mjs`

**Evidence** Reproduced on a local server: a room with six unread replies kept its badge after being opened and read to its end, while Threads was empty. Extends DEC-20261218-8c809f.

**Revisit** If the room list shows a separate mark for unread threads, or replies also sent to the room should count in it.
