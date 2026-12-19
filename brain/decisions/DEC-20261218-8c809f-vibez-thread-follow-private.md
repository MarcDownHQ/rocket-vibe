# DEC-20261218-8c809f Vibez thread follows are private and also-in-room is opt-in

**Kind** Rule

**Status** active

**Who** unknown, implemented in 814c74721.

**When** 2026-10-11

**What** Vibez keeps who follows a thread account-scoped (personal_follow with its own revision), stores an explicit unfollow as a row, returns replies also sent to the room only to a client that asks (also_in_room=true), and leaves encrypted threads out of the list.

**Why** A public root refresh must not leak or roll back a follow and needs no new Change variant older clients would fail to parse; another member's reply must not undo an unfollow; older clients page history from the oldest row they show; encrypted roots are opaque routing whose deletions the server cannot see.

**Where** `apps/server/src/threads.rs#follow`; `apps/server/src/threads.rs#personalize`; `apps/server/migrations/0058_thread_follows.sql`; `apps/web/src/ui/thread.tsx#showThread`.

**Tests** `apps/desktop/crates/rv-core/tests/native_thread_inbox.rs`. `apps/web/tests/threads.mjs`

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Implemented in 814c74721 (2026-10-11), recorded in a564c926d.

**Revisit** If all clients are known to understand also-in-room replies.
