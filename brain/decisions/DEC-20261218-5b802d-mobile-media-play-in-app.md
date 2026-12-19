# DEC-20261218-5b802d Media play inside the app with native players

**Kind** Rule

**Status** active

**Who** Unknown; implemented in f14ef3d0b, 036b84f3d and 672d727c1.

**When** 2026-07-11

**What** Audio and voice messages play in place through expo-audio, videos through expo-video, images in a full-screen native Modal viewer with its own gesture root; downloads and shares run in the background keyed by the file's server path (a second start on the same file is ignored) with progress on the row and a toast at the end; link cards draw what the server unfurled.

**Why** Leaving the app to play a file loses the conversation and, with protected files, needs credentials elsewhere; native players keep to the no-WebView, native-first constraint.

**Where** `apps/mobile/ui/audioPlayer.tsx` `apps/mobile/ui/videoPlayer.tsx` `apps/mobile/ui/imageViewer.tsx` `apps/mobile/ui/transfers.ts#transfer` `apps/mobile/ui/transferBar.tsx` `apps/mobile/ui/attachmentActions.ts#saveInBackground` `apps/mobile/ui/linkCard.tsx`

**Tests** `apps/mobile/lib/attachment.test.ts` `apps/mobile/lib/linkPreview.test.ts`

**Evidence** Commits f14ef3d0b (2026-07-11, voice player), 036b84f3d (2026-07-11, image viewer), 672d727c1 (2026-07-12, video), 4c2fb3a25 (2026-07-12, link previews), 9d10829fd (2026-09-23, background downloads); brain/features/media-playback.md.

**Revisit** If a file type needs a viewer no native module provides.
