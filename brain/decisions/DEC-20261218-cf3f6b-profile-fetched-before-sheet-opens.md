# DEC-20261218-cf3f6b A profile is fetched before its sheet opens

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in 696ee98ad after the user saw the sheet jump.

**When** 2026-07-13

**What** Opening a profile fetches `users.info` and settles the call probe before navigating; the screen reads that hand-off entry on its first frame, and every opening fetches again, so it is not a freshness cache.

**Why** The profile is a `formSheet` sized to its first render: content arriving later made its height jump.

**Where** `apps/mobile/lib/profilePreload.ts#openProfileCard` `apps/mobile/lib/profilePreload.ts#loadProfile` `apps/mobile/lib/profilePreload.ts#readPreloadedProfile`

**Tests** `apps/mobile/lib/profilePreload.test.ts`

**Evidence** 696ee98ad (2026-07-13, "preload the card before opening the sheet"). Renamed from `lib/profilPreload.ts` in 0dd3a645d.

**Revisit** Revisit if react-native-screens resizes a fitToContents sheet after its first render.
