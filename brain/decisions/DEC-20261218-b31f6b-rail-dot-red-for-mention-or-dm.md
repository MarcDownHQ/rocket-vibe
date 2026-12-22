# DEC-20261218-b31f6b Another server's dot is red for a mention or a DM

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-11-07

**What** The rail dot of an account not on screen follows the room list badge's attention rule (unread in a direct conversation, or a mention elsewhere): red when it holds one, the usual colour for plain unread; a push marks a server plain unread only.

**Why** Attention should look the same on the rail as in the list; a push payload does not say whether it was a mention.

**Where** `apps/desktop/crates/rv-core/src/rooms.rs#attention` `apps/mobile/lib/accountUnread.ts#subscriptionsUnread` `apps/mobile/ui/serverRail.tsx` `apps/mobile/ui/serverDots.ts`

**Tests** `apps/mobile/lib/accountUnread.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Another server's dot is red for a mention or a DM (2026-11-07)'. Commit 19a971407.

**Revisit** If push payloads start carrying mention information.
