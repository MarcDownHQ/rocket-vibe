# DEC-20261218-da6d32 A Mattermost in-room search resolves its exact scope first

**Kind** Rule

**Status** active

**Who** unknown, implemented in 1f116cd68.

**When** 2026-10-11

**What** Before searching one room on Mattermost the app reads the channel and builds an exact `in:` scope (the channel's name, or a DM's or group's member identities), refusing an identity with spaces, commas, colons, `@` or quotes rather than searching wider.

**Why** The server truncates search results before any client-side filter could keep the room's own, so a loose search could miss every match of the room.

**Where** `apps/mobile/providers/mattermost/search.ts#roomSearchTarget`

**Tests** `apps/mobile/providers/mattermost/search.test.ts`

**Evidence** Commit 1f116cd68 (2026-10-11, 'scope Mattermost conversations before limiting results').

**Revisit** If Mattermost adds a channel id filter to post search.
