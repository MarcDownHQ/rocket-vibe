# DEC-20261223-cc5cb8 Slack follows Slack, and names what it cannot draw

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of a provider audit to be fixed, with a clear placeholder for any message kind the apps cannot render (2026-12-23). The implementing agent chose the rules below.

**When** 2026-12-23

**What** Blocks are rendered when they say more than the text; a block, element or file that is not drawn is named unless the message already says something. A stored message missing from a complete page that spans it is deleted, using ids read before the page was asked for. A muted room counts only its mentions, joins and leaves are not unread, and rooms left, archived or renamed elsewhere follow at once. A reply in a thread I started, wrote in or follow notifies on the desktop, Slack's own subscription having the last word. On Android frames wait only for their own room.

**Why** Slack offers no changed-since read, so a deletion missed while offline can only be seen by comparing pages. Reading the ids first keeps a message that arrives during the request. A page cut by the plan's limit proves nothing about what it leaves out.

**Where** `apps/desktop/crates/rv-core/src/slack/sync.rs` `apps/desktop/crates/rv-core/src/slack/threads.rs` `crates/rv-provider/src/rest/slack.rs` `crates/rv-slack/src/blocks.rs` `crates/rv-slack/src/directory.rs` `crates/rv-slack/src/lib.rs` `crates/rv-slack/src/service.rs` `crates/rv-slack/src/translate.rs` `packages/provider-slack/src/blocks.ts` `packages/provider-slack/src/catchUp.ts` `packages/provider-slack/src/client.ts` `packages/provider-slack/src/directory.ts` `packages/provider-slack/src/history.ts` `packages/provider-slack/src/index.ts` `packages/provider-slack/src/live.ts` `packages/provider-slack/src/rtm.ts` `packages/provider-slack/src/threads.ts` `packages/provider-slack/src/translator.ts`

**Tests** `apps/desktop/crates/rv-core/tests/slack.rs` `packages/provider-slack/src/blocks.test.ts` `packages/provider-slack/src/catchUp.test.ts` `packages/provider-slack/src/history.test.ts` `packages/provider-slack/src/live.test.ts` `packages/provider-slack/src/rtm.test.ts` `packages/provider-slack/src/translator.test.ts`

**Evidence** Tests on synthetic frames, each failing without its fix. The preference, `thread_subscribed` and `file_access` shapes come from other clients' code and are not probed on a real workspace.

**Revisit** If Slack offers a list of changes, or a probe contradicts one of these shapes.
