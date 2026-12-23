# DEC-20261218-3bc430 Slack and Teams sends carry a stable client id the service echoes

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in b97732961 (Slack) and 8c2835487 (Teams).

**When** 2026-10-14

**What** Where the service mints the message id (Slack's `ts`, Teams' id), the optimistic row keeps its own client id and leaves with a value derived from it (`client_msg_id`, `clientmessageid`), the same on every attempt and across restarts; the echo of that value from me, in history or the live stream, is what proves a delivery. An envelope refusal is a failure; a lost answer (timeout, network, 5xx) or a replay of a row that may have gone out first looks for the marker in the recent messages, and the marker is never trusted to make a replay safe.

**Why** Neither service lets a client choose the message id, unlike Rocket.Chat's `_id` (DEC-20261218-55d986), and whether they deduplicate on the marker is not established.

**Where** `packages/provider-slack/src/outbox.ts#clientMsgId` `packages/provider-slack/src/outbox.ts#SlackOutbox` `packages/provider-teams/src/outbox.ts#clientMessageId` `packages/provider-teams/src/outbox.ts#TeamsOutbox`

**Tests** `packages/provider-slack/src/outbox.test.ts` `packages/provider-teams/src/provider.test.ts`

**Evidence** Commits b97732961 (Slack outbox), 8c2835487 (Teams outbox). No legacy decision entry; rule stated in both outboxes' doc comments, mirrored by `pass_teams` in the desktop outbox. Teams does not deduplicate on the marker (probed 2026-12-23, DEC-20261223-e95307).

**Revisit** If Slack or Teams documents deduplication on the client marker, or lets a client choose the id.
