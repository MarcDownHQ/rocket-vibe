# DEC-20261218-9357f2 Room paging stops on a boundary that does not move

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 186903aab.

**When** 2026-07-31

**What** Paging a room back counts progress only when a message strictly older than the boundary arrives (pageMovedBack), advances the boundary from that page alone (advanceBound), and stops once two pages left it unchanged (boundIsStuck).

**Why** A page answering the same boundary again made the screen request page after page until Rocket.Chat's 10 calls per minute answered 429; both lessons were paid in rate limits.

**Where** `apps/mobile/ui/roomPagination.ts#pageMovedBack` `apps/mobile/ui/roomPagination.ts#advanceBound` `apps/mobile/ui/roomPagination.ts#boundIsStuck`

**Tests** `apps/mobile/ui/roomPagination.test.ts`

**Evidence** Commit 186903aab (2026-07-31, test nets); brain/features/room-view.md describes the two lessons; Rocket.Chat REST limit from brain/architecture/rocket-chat-facts.md (10 calls/min measured).

**Revisit** If history paging moves to a cursor the server guarantees to advance.
