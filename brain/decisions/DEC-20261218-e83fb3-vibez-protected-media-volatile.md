# DEC-20261218-e83fb3 Vibez protected media live in bounded per-session memory

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in 233e89258, 8fe11b858, 97c09c4f6 and d569784d1.

**When** 2026-10-03

**What** Vibez avatars, custom emoji, files, previews and social images are read through the active account's authenticated client and kept as volatile handles in bounded memory caches (avatars at most 128 entries and 32 MiB, social images 64 and 24 MiB) scoped to that provider; no media URL carries a bearer token, and a preview is reused only after a SQL check that the account may still see it.

**Why** A token in a media URL could leave the process through the image pipeline or logs, and memory scoped to the session dies with a sign-out or account switch.

**Where** `apps/mobile/lib/nativeAvatars.ts#nativeAvatarUri` `apps/mobile/lib/nativeAvatars.ts#MAX_ENTRIES` `apps/mobile/lib/nativeFiles.ts#nativeFileUri` `apps/mobile/lib/nativePreviews.ts#nativePreviewUri` `apps/mobile/lib/socialImages.ts#cachedSocialImage`

**Tests** `apps/mobile/lib/nativeAvatars.test.ts` `apps/mobile/lib/nativeFiles.test.ts` `apps/mobile/lib/nativePreviews.test.ts` `apps/mobile/lib/socialImages.test.ts`

**Evidence** Native profiles and protected avatars 233e89258, files 8fe11b858, previews 97c09c4f6 (all 2026-10-03); social images d569784d1 (2026-12-01).

**Revisit** Revisit if Vibez serves media at signed, short-lived URLs that a disk cache could hold.
