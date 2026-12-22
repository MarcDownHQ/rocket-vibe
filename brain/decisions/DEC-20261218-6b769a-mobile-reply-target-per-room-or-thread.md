# DEC-20261218-6b769a A reply target is armed per room or thread

**Kind** Rule

**Status** active

**Who** Unknown; implemented in d04b9ec3e and 102aa1b2c.

**When** 2026-07-17

**What** The action sheet and the swipe (a row dragged right past 64 px, failing on a vertical move so the list scrolls) arm the same reply target in a module store keyed rid or rid:threadId, under one set of Reply rules (no system event, no read-only room, no encrypted room outside Vibez, no server without quotes), shown in a banner above the composer.

**Why** A room and a thread stacked on it must never steal each other's target, and the two gestures must refuse the same messages.

**Where** `apps/mobile/ui/reply.ts#requestReply` `apps/mobile/ui/replyBanner.tsx#ReplyBanner` `apps/mobile/ui/quickReply.ts#quickReply` `apps/mobile/ui/swipeToReply.tsx#SwipeToReply`

**Tests** `apps/mobile/ui/reply.test.ts`

**Evidence** Commits d04b9ec3e (2026-07-17, reply as a quote), 720e64f83 and 102aa1b2c (2026-12-05, swipe to reply); brain/features/composer.md.

**Revisit** If replies become a server-side relation instead of a quoted permalink.
