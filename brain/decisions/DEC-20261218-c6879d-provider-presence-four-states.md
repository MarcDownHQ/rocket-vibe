# DEC-20261218-c6879d Every provider's presence maps onto the app's four states

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in eda0ef8ab (Mattermost), f1100377e (Slack) and 2be8d0286 (Teams).

**When** 2026-10-11

**What** Presence, mine and other people's, is `online`, `away`, `busy` or `offline` on every account, Rocket.Chat's own four, mapped per server: Mattermost's `dnd` reads as busy and busy is written as `dnd`; Slack, which knows only active and away, sets busy and offline as away and lets `auto` report me active while a client of mine is connected; Teams reads people in batches from the Unified Presence Service (`getpresence`), sets mine with `forceavailability`, and maps its availabilities onto the four, with busy written as `Busy` (DEC-20261224-60a763); an answer about another user or with an unknown status when setting mine is an error, never shown.

**Why** The status menu, dots and filters stay one implementation for every server; a service state with no match is folded into the nearest of the four rather than adding states only one provider has, and a status the server did not confirm for this account must not be displayed as the user's own.

**Where** `packages/provider-api/src/presence.ts` `packages/provider-slack/src/activity.ts#slackPresence` `packages/provider-teams/src/presence.ts#availabilityStatus` `packages/provider-teams/src/presence.ts#statusAvailability` `apps/mobile/providers/mattermost/activity.ts#mattermostActivity`

**Tests** `packages/provider-slack/src/activity.test.ts` `packages/provider-teams/src/presence.test.ts` `apps/mobile/providers/mattermost/activity.test.ts` `apps/web/tests/navigation.mjs`

**Evidence** Commits eda0ef8ab (2026-10-11, 'preserve backend status and refresh confirmed avatar'), f1100377e (Slack activity), 2be8d0286 (Teams presence), f74315e88 (`PresenceStatus` moved into provider-api). No legacy decision entry.

**Revisit** If the apps add a custom status, Mattermost adds statuses, or a provider's state cannot be folded without misleading people (for example Teams' in a call or presenting).
