# DEC-20261218-b2b6a9 Slack history bounds are turned back into exact ts

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in 95f7163bc.

**When** 2026-10-14

**What** Slack bounds history by exact `ts` while the screens hand millisecond bounds: the exact `ts` of every message read is indexed by millisecond so a bound turns back into the oldest exact one, and a miss (a bound read from the database after a restart) asks for everything up to the end of that millisecond, inclusive, the upserts dropping what is already stored.

**Why** Several Slack messages can share a millisecond; a rounded bound would skip or repeat them at page boundaries.

**Where** `packages/provider-slack/src/history.ts#SlackHistory` `packages/provider-slack/src/client.ts#exactTimestamp` `packages/provider-slack/src/client.ts#latestOfMs` `packages/provider-slack/src/client.ts#oldestOfMs`

**Tests** `packages/provider-slack/src/history.test.ts`

**Evidence** Commit 95f7163bc; history.test.ts pages 120 messages three to a millisecond. No legacy decision entry.

**Revisit** If the store keeps Slack's exact `ts` as the message time, or Slack adds a millisecond-bounded read.
