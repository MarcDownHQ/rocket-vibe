# DEC-20261218-e89006 Mattermost media authenticate by header, images through a local copy

**Kind** Rule

**Status** active

**Who** unknown, recorded in bed874534.

**When** 2026-10-08

**What** On Mattermost and kChat images are downloaded with the bearer token and shown from the cache, and downloads and players send the header themselves.

**Why** The server refuses a token in the URL, the MMAUTHTOKEN cookie would shadow the bearer on every POST, and React Native's Image drops source.headers on Android.

**Where** `apps/mobile/ui/authorizedImage.ts`; `apps/mobile/ui/authorizedMedia.ts`; `apps/mobile/providers/mattermost/auth.ts`; `packages/provider-api/src/mediaAuth.ts`. `apps/mobile/lib/authorizedMediaCache.ts#AuthorizedMediaCache` `apps/mobile/lib/mediaAuth.ts`

**Tests** `packages/provider-api/src/mediaAuth.test.ts`; `apps/mobile/lib/authorizedMediaCache.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Other servers'. Probed on Mattermost 11.11 (brain/architecture/mattermost-facts.md).

**Revisit** If React Native's Image honours headers on Android.
