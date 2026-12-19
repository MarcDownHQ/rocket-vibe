# DEC-20261218-381404 Decrypted quotes live only in the final render

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 2b53f8760.

**When** 2026-10-05

**What** Decrypted quote cards are produced for the final render only; the ordinary cache, the smoothing buffer, the action sheet and route parameters keep references, and private widgets remount when the room's membership version changes.

**Why** Plaintext copied into long-lived caches or parameters outlives the membership that allowed reading it.

**Where** `apps/mobile/ui/privateQuotes.ts#usePrivateQuotes` `apps/mobile/ui/roomMembership.tsx#RoomMembershipBound`

**Tests** `apps/mobile/providers/vibez/cryptoQuoteReader.test.ts` `apps/mobile/providers/vibez/cryptoOrdinaryQuotes.test.ts`

**Evidence** Commit 2b53f8760 (2026-10-05, private quotes in ordinary Android conversations); merged into master by cffb65101.

**Revisit** If decrypted projections move into the native module entirely.
