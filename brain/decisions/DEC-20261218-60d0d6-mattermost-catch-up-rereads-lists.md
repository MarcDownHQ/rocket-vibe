# DEC-20261218-60d0d6 Mattermost catch-up rereads the lists and reads rooms since a time

**Kind** Rule

**Status** active

**Who** unknown, implemented in e3d3f3fc7.

**When** 2026-10-08

**What** The Mattermost global catch-up rebuilds rooms and memberships from `/users/me/channels` and `/users/me/channel_members` (every team and DM in one read each), a room's catch-up reads `posts?since=` (edits and deletions included), and the newest root post of the 40 most recently active rooms is fetched for the list's preview.

**Why** Mattermost has no `updatedSince` delta and `/users/me/channels` ignores paging, but the lists are a few hundred rows; `?since=` is fast server-side unlike Rocket.Chat's `chat.syncMessages`; a channel carries no last-message text.

**Where** `apps/mobile/providers/mattermost/catchUp.ts#MmCatchUp`

**Tests** `apps/mobile/providers/mattermost/catchUp.test.ts`

**Evidence** Commit e3d3f3fc7 (2026-10-08); paging and `since` behaviour probed on 11.11 and kChat (standing instructions, 'Mattermost and kChat facts').

**Revisit** If Mattermost adds a delta route for channels and memberships, or accounts reach thousands of channels.
