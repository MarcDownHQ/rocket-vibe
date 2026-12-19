# DEC-20261218-d1268c Switching account reopens its last room; desktop history crosses accounts

**Kind** Rule

**Status** active

**Who** unknown, recorded in 0ad1e0578.

**When** 2026-10-17

**What** Switching to an account reopens its last room, kept per account on the device and yielding to a link, a notification or a room opened meanwhile; the desktop's back and forward history names each entry's account and switches back to it; Android keeps its system back stack and does not reopen at a cold start.

**Why** An empty pane or bare list after a switch made every switch two clicks, and wiping history on switch meant back never reached the other server's room.

**Where** `apps/desktop/crates/rv-core/src/last_room.rs#save`; `apps/mobile/ui/lastRoomStore.ts#rememberLastRoom`; `apps/mobile/ui/lastRooms.ts#reopenDecision`.

**Tests** `apps/desktop/crates/rv-core/src/last_room.rs` unit tests; `apps/mobile/ui/lastRooms.test.ts` covers the reopen decision.

**Evidence** Moved from brain/decisions.md, section 'Desktop'.

**Revisit** If people want the last room to follow them across devices.
