# DEC-20261218-b2a35b Changing my email or username needs my password and a second factor

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in a151a3d87.

**When** 2026-07-13

**What** My own profile writes status through `users.setStatus`, never guarded, and name, bio, email and username through `users.updateOwnBasicInfo`, where an email or username change sends the SHA-256 of the current password and replays with the second-factor code on `totp-required`, like login.

**Why** The server guards these changes; asking for the password up front and replaying the second factor avoids a failed save, and the password never travels in clear.

**Where** `apps/mobile/lib/myProfile.ts#saveBasicInfo` `apps/mobile/lib/myProfile.ts#requiresPassword` `apps/mobile/lib/myProfile.ts#saveStatus`

**Tests** `apps/mobile/lib/myProfile.test.ts`

**Evidence** a151a3d87 (2026-07-13, the My profile screen). Renamed from `lib/monProfil.ts` in 0dd3a645d.

**Revisit** Revisit if Rocket.Chat changes `users.updateOwnBasicInfo` or its second-factor rules.
