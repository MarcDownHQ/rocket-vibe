# DEC-20261218-eca930 The Mattermost listener expands events; translators stay synchronous

**Kind** Rule

**Status** active

**Who** unknown, recorded in bed874534.

**When** 2026-10-08

**What** MmLive resolves users, fetches what an event lacks and derives unread counts locally before the translator runs, instead of making Translator asynchronous for every provider.

**Why** Mattermost names users by id and sends no membership on a new post; keeping translators synchronous avoids changing every provider.

**Where** `apps/mobile/providers/mattermost/live.ts#MmLive`; `packages/provider-api/src/provider.ts#Translator`; `apps/mobile/providers/mattermost/directory.ts`.

**Tests** `apps/mobile/providers/mattermost/live.test.ts`; `apps/mobile/providers/mattermost/unread.test.ts`; `apps/mobile/providers/mattermost/directory.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Other servers'.

**Revisit** If another provider needs the same expansion, consider moving it into the shared listener.
