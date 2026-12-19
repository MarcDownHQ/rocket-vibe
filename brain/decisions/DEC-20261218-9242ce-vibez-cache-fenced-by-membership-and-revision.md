# DEC-20261218-9242ce The desktop's Vibez cache is fenced by membership and journal revision

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agent in 0d5968bc4, 19871f050, a4df1fd1c and ab0cb0275.

**When** 2026-10-02

**What** In the desktop's Vibez store a draft, a thread draft or read, a cached read state and a room's write-rights hint are keyed to the membership that produced them and to the room's journal revision: a write queued before an authoritative purge or a membership change is dropped, personal read versions move independently of room metadata and rights, and unread badges and the opening boundary count sequence positions, never arrival order.

**Why** Live frames, catch-up pages and late HTTP answers arrive out of order; without the fence a reply from a former membership or an older revision would resurrect a draft, a right or an unread count the server has since withdrawn.

**Where** `apps/desktop/crates/rv-core/src/native/store/membership.rs#set_draft_from_membership` `apps/desktop/crates/rv-core/src/native/store/room_access.rs#cache_room_access` `apps/desktop/crates/rv-core/src/native/store/read_states.rs#cache_read_state` `apps/desktop/crates/rv-core/src/native/read_presentation.rs#badges` `apps/desktop/crates/rv-core/src/native/store/threads.rs#set_thread_draft_from_membership`

**Tests** `apps/desktop/crates/rv-core/tests/native_room_info.rs` (late cross-scope payloads rejected) `apps/desktop/crates/rv-core/src/native/store/threads/tests.rs`

**Evidence** 0d5968bc4 (fence open composers across membership, 2026-10-02), 19871f050 (personal read cache, 2026-10-02), a4df1fd1c (effective write rights, 2026-10-02), 0a2147b6b (read presentation, 2026-10-02), ab0cb0275 (native threads, 2026-10-03). Who asked for the fences is not recorded.

**Revisit** When the Vibez journal carries membership generations itself, let the store compare those instead of its own widget lifetimes.
