# DEC-20261218-e36416 Video link cards come from the URL, playback outside the app

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in fc8ed23bc.

**When** 2026-07-12

**What** YouTube, Dailymotion and Vimeo links get a card as soon as they are in the text: the id comes from the URL pattern, the thumbnail is rebuilt where it is predictable, the title is matched from what the server unfurled, and a tap opens the native app or browser rather than playing inline.

**Why** Inline playback would need a WebView, which ROADMAP 4.2 forbids, and the card should not wait for the server's unfurl.

**Where** `apps/mobile/lib/videoLinks.ts#detectVideoLinks` `apps/mobile/lib/videoLinks.ts#videoId`

**Tests** `apps/mobile/lib/videoLinks.test.ts`

**Evidence** fc8ed23bc (2026-07-12). Renamed from `lib/liensVideo.ts` in 0dd3a645d.

**Revisit** Revisit if a native player for these services becomes acceptable or Vimeo thumbnails become predictable.
