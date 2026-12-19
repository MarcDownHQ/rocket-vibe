# DEC-20261218-d9e41e Vibez rooms order messages by journal position

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 997f03fed.

**When** 2026-10-01

**What** The provider picks the order: Rocket.Chat-like rooms sort by time then id, a Vibez room by its journal position (rows without one, still pending, first) then time; the message renderer stays shared.

**Why** Vibez applies its journal atomically and clocks can disagree; its position is the authoritative order.

**Where** `apps/mobile/ui/messageOrder.ts#messageOrder`

**Tests** `apps/mobile/providers/vibez/chat.test.ts`

**Evidence** Commit 997f03fed (2026-10-01, connect the apps to both chat backends).

**Revisit** If every provider exposes a server sequence.
