# DEC-20261218-c207b0 Protected media are cached per account and played in GTK's own frames

**Kind** Rule

**Status** active

**Who** unknown, implemented in 6eda44807, 1a402bb65 and 74411c371.

**When** 2026-10-08

**What** Images, videos and audio of a conversation are fetched with the session, kept in IndexedDB per account within a 250 MiB budget (oldest evicted first) and shown inline in GTK's frames: images at GTK's inline size limits with its image menu (full-size copy, save, open), videos in the 16:9 card with the app's own controls rather than the browser's, audio with its own bar; the viewer closes and private pixels are dropped when membership is withdrawn.

**Why** Files and avatars need authentication, so the browser cannot load them by URL; the budget bounds a quota the browser may otherwise evict wholesale, and matching GTK keeps one look across apps.

**Where** `apps/web/src/media.ts#cacheMedia` `apps/web/src/image-attachment.ts#imageAttachment` `apps/web/src/video-attachment.ts#videoAttachment` `apps/web/src/audio.ts#audioControls`

**Tests** `apps/web/tests/images.mjs` `apps/web/tests/media.mjs`

**Evidence** 6eda44807 (2026-10-08) media cache; 1a402bb65 (2026-10-09, GTK image frames and viewer actions); 74411c371 (2026-10-09, inline media playback); brain/architecture/web-client.md, 'State and transport'.

**Revisit** If the server serves media through signed URLs the browser can cache by itself.
