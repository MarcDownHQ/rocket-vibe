# DEC-20261218-595f38 Mobile keeps a hot-room LRU; desktop subscribes to __my_messages__

**Kind** Rule

**Status** active

**Who** unknown; mobile implemented in d2d996d56, desktop in 6c533cd78.

**When** 2026-07-25

**What** Mobile keeps up to 3 recently left rooms subscribed instead of the all-rooms key, so re-entering skips a slow syncMessages; the desktop core subscribes to __my_messages__ at session start and keeps deletions per open room.

**Why** The all-rooms key would deliver all 25 rooms' traffic continuously on a phone (battery, data), while re-entering a room cost a 3 to 4 s syncMessages; a desktop pays little for the traffic.

**Where** `apps/mobile/ui/hotRooms.ts#keepWarm`; `apps/desktop/crates/rv-core/src/session.rs#MY_MESSAGES`.

**Tests** `apps/mobile/ui/hotRooms.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Mobile LRU d2d996d56 (2026-07-25); the all-rooms key documented in b7a73f19f; desktop core 6c533cd78 (2026-09-22).

**Revisit** If mobile battery measurements show the all-rooms stream is cheap enough.
