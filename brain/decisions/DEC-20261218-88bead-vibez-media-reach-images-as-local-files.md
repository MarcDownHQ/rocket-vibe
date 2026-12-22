# DEC-20261218-88bead Vibez media reach the image view as local files

**Kind** Rule

**Status** active

**Who** Unknown; implemented on feature/rocketvibe-server, merged in cffb65101.

**When** 2026-10-05

**What** Vibez avatars, custom emoji, link previews and private files are fetched by the provider (bearer, redirects, decryption) into local files; image components only ever see local pixels.

**Why** The image library would otherwise need the session bearer, and a private file must be verified and decrypted before display.

**Where** `apps/mobile/ui/nativeAvatar.ts#useNativeAvatar` `apps/mobile/ui/nativePreview.ts#useNativePreview` `apps/mobile/ui/nativeFiles.ts#mountNativeFiles`

**Tests** `apps/mobile/lib/nativeAvatars.test.ts` `apps/mobile/lib/nativePreviews.test.ts`

**Evidence** Merge cffb65101 (2026-10-05); 8fe11b858 (2026-10-03, private media readers); brain/features/e2ee-private-files.md.

**Revisit** If Vibez serves media through signed URLs.
