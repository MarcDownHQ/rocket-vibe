# DEC-20261218-966a4d Avatar versions go in the URL query

**Kind** Rule

**Status** active

**Who** unknown, implemented in 7673f3aeb.

**When** 2026-07-11

**What** Avatar URLs carry avatarETag as a query parameter, and a no-photo marker replaces it when the photo is reset.

**Why** /avatar/<user> has a one-hour cache and no ETag, so Android's image cache freezes the URI; a reset arrives without an etag and the old URL would serve the old photo.

**Where** `apps/mobile/lib/upload.ts#avatarUrl`; `apps/mobile/lib/upload.ts#AVATAR_NO_PHOTO`; `apps/mobile/providers/rocketchat/translator.ts`; `apps/mobile/ui/identities.tsx`; `apps/mobile/ui/identityStore.ts`.

**Tests** `apps/mobile/lib/sync.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Avatars 7673f3aeb (2026-07-11); cache headers probed on 8.5 (brain/architecture/rocket-chat-facts.md).

**Revisit** If Rocket.Chat serves avatars with an ETag.
