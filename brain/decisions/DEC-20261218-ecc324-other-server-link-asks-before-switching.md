# DEC-20261218-ecc324 A link for another server asks before switching

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 128d0ce60.

**When** 2026-07-31

**What** A room link or notification carrying ?host= for a server other than the active one lands on an explicit switch-to-that-server screen in the room route instead of switching silently.

**Why** A silent switch could open the wrong account's room or drop the user out of the conversation they were in.

**Where** `apps/mobile/app/room/[rid].tsx`

**Tests** `apps/mobile/lib/systemLinks.test.ts` `apps/mobile/lib/roomLink.test.ts`

**Evidence** Commit 128d0ce60 (2026-07-31, multi-server deep link), renamed OtherServer in ed9f9c55e; brain/features/login-and-servers.md.

**Revisit** If the app signs in to several servers at once on mobile.
