# DEC-20261224-3cb406 A direct conversation closed in Slack is kept off the list

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the comparison with other clients to be fixed (2026-12-23). The implementing agent chose the rule.

**When** 2026-12-24

**What** A one-to-one Slack conversation absent from the boot's `ims`, or named by `im_close`, stays stored and leaves the list. A new message, something unread in it or `im_open` lists it again. When the boot cannot be read, what was known stays. A group conversation's `is_open` is not used. One with a deleted account is not listed.

**Why** Slack hides them, and its room list returns them unmarked, so every conversation ever closed was shown. Deleting them instead would lose their history and break the roster rule of DEC-20261219-3fd019.

**Where** `crates/rv-slack/src/service.rs` `crates/rv-slack/src/translate.rs#subscription` `apps/desktop/crates/rv-core/src/slack/sync.rs` `packages/provider-slack/src/catchUp.ts#SlackCatchUp` `packages/provider-slack/src/live.ts#SlackLive` `packages/provider-slack/src/translator.ts`

**Tests** `apps/desktop/crates/rv-core/tests/slack.rs` `crates/rv-slack/src/translate.rs` `packages/provider-slack/src/catchUp.test.ts` `packages/provider-slack/src/live.test.ts`

**Evidence** Probed on 2026-12-24 on a workspace that is not Grid: closing a conversation sends `im_close`, takes it out of `client.userBoot` and `client.counts`, and leaves it in `users.conversations`. Both groups of that account said `is_open: false` in the boot and `true` in the list.

**Revisit** On a real Grid account, or if Slack marks closed conversations in `users.conversations`.
