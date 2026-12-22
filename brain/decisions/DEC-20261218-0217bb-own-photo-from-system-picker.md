# DEC-20261218-0217bb My photo comes from the system picker

**Kind** Rule

**Status** active

**Who** Unknown; implemented in a151a3d87.

**When** 2026-07-13

**What** My profile picks a photo with the system photo picker (no gallery permission), crops it square and compresses it before users.setAvatar.

**Why** The system picker needs no storage permission, and a square, compressed image fits every avatar display and upload limit.

**Where** `apps/mobile/app/my-profile.tsx` `apps/mobile/ui/pickAvatar.ts#pickAvatar`

**Tests** `apps/mobile/lib/myProfile.test.ts` `apps/mobile/lib/upload.test.ts`

**Evidence** Commit a151a3d87 (2026-07-13, My profile screen); brain/features/avatars.md.

**Revisit** If avatars accept non-square images.
