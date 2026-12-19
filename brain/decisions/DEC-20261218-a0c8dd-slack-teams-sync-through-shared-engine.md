# DEC-20261218-a0c8dd Slack and Teams feed the shared sync engine, people resolved before translation

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in 95f7163bc (Slack) and 8c2835487 (Teams).

**When** 2026-10-14

**What** Slack and Teams accounts write the store through the same `SyncEngine` and synchronous `Translator` as the other servers: their REST catch-up and live frames hand over raw documents tagged with their room after an asynchronous step resolves what the documents name only by id (Slack's directory reads unknown users and bots with `ensure` for a whole page, photos come from the profiles it has met). Slack's catch-up rebuilds rooms and badges from `users.conversations` and the internal `client.counts`, keeping the badges as they were when that fails; Slack's listener reports connected at once so the catch-up never waits on the socket.

**Why** Keeps every translator synchronous, as for Mattermost (DEC-20261218-eca930), and the screens and stores protocol-neutral; Slack names people by id only and has no changed-since read.

**Where** `packages/provider-teams/src/sync.ts#TeamsSync` `packages/provider-teams/src/sync.ts#TeamsTranslator` `packages/provider-slack/src/catchUp.ts#SlackCatchUp` `packages/provider-slack/src/live.ts#SlackLive` `packages/provider-slack/src/listener.ts#SlackIdleListener` `packages/provider-slack/src/directory.ts#SlackDirectory` `packages/provider-slack/src/avatars.ts` `crates/rv-slack/src/directory.rs`

**Tests** `packages/provider-slack/src/catchUp.test.ts` `packages/provider-slack/src/live.test.ts` `packages/provider-slack/src/directory.test.ts` `packages/provider-slack/src/testing.ts` `crates/rv-slack/src/directory.rs` `packages/provider-teams/src/provider.test.ts`

**Evidence** Commits 95f7163bc (mobile Slack provider), 8c2835487 (mobile Teams provider), ff096e837 (desktop Slack). No legacy decision entry; the shape follows the Mattermost listener decision.

**Revisit** If `Translator` becomes asynchronous, or Slack offers a changed-since read.
