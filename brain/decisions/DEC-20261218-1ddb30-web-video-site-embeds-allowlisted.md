# DEC-20261218-1ddb30 Video-site links embed only YouTube, Vimeo and Dailymotion

**Kind** Rule

**Status** active

**Who** unknown, implemented in 74411c371 by the implementing agent.

**When** 2026-10-09

**What** A message link to YouTube (through `youtube-nocookie.com`), Vimeo or Dailymotion becomes a canonical video card that embeds the player only after the user presses play; cards for the same video are deduplicated, the embed survives live updates, and any other site stays a plain link or preview; the page's CSP frames only these three origins.

**Why** Embedding any third-party frame would widen the CSP and let arbitrary sites run in the client; a click before loading keeps tracking off until the user asks.

**Where** `apps/web/src/video-links.ts#videoLinks` `apps/web/src/video.ts#videoOrigin` `apps/web/src/video.ts#videoCard`

**Tests** `apps/web/tests/video-links.test.ts` `apps/web/tests/media.mjs` (canonical video-site cards are deduplicated and keep the embed on live updates)

**Evidence** 74411c371 (2026-10-09); brain/architecture/web-client.md, 'Delivery and design' (CSP frames limited to YouTube, Vimeo and Dailymotion).

**Revisit** When another video site is asked for (the CSP and the allowlist change together).
