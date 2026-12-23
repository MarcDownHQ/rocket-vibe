# DEC-20261219-3fd019 Slack workspace discovery, presence and reactions

**Kind** Rule

**Status** active

**Who** The maintainer requested the upstream discrepancies be resolved. The implementing agent chose the protocol checks and fallbacks.

**When** 2026-12-19

**What** Discover Grid workspace hosts from an organization session at web sign-in, then authenticate each workspace separately. Use the boot roster (channels and ims) merged with every page of client.dms (im.list until 2026-12-22, issue #6) only on enterprise_is_restricted, and fail the pass when either direct list is missing. Report activity at most once a minute, retain profile changes, filter strangers in new DM search and resolve emoji aliases within eight steps. Remove the recorded reaction name when available.

**Why** An organization does not identify a workspace. Slack disallows a new DM to a stranger. An emoji can have several names and the server records the one used. Slack retired im.list and names only methods Grid restricts in its place; the boot alone may leave out closed conversations and client.dms alone leaves out others, and a roster missing rooms purges them.

**Where** `apps/desktop/crates/rv-core/src/session.rs` `crates/rv-provider/src/rest/slack.rs` `crates/rv-slack/src/account.rs` `crates/rv-slack/src/browser_login.rs` `crates/rv-slack/src/directory.rs` `crates/rv-slack/src/emojis.rs` `crates/rv-slack/src/live.rs` `crates/rv-slack/src/service.rs` `crates/rv-slack/src/translate.rs` `packages/provider-slack/src/actions.ts` `packages/provider-slack/src/catchUp.ts` `packages/provider-slack/src/client.ts` `packages/provider-slack/src/directory.ts` `packages/provider-slack/src/emojis.ts` `packages/provider-slack/src/index.ts` `packages/provider-slack/src/live.ts` `packages/provider-slack/src/rtm.ts` `packages/provider-slack/src/translator.ts` `packages/provider-slack/src/webSignIn.ts`

**Tests** `apps/desktop/crates/rv-core/tests/slack.rs` `crates/rv-slack/src/browser_login.rs` `crates/rv-slack/src/live.rs` `crates/rv-slack/src/service.rs` `packages/provider-slack/src/actions.test.ts` `packages/provider-slack/src/catchUp.test.ts` `packages/provider-slack/src/emojis.test.ts` `packages/provider-slack/src/rtm.test.ts` `packages/provider-slack/src/webSignIn.test.ts`

**Evidence** Clean-room comparison with punarinta/make-slack-great-again at 45bd7d21. Synthetic responses exercise enterprise login, roster pagination, typing and reaction removal. Method answers without a token and the shape of both reads on a workspace that is not Grid, probed on 2026-12-22.

**Revisit** Recheck on a live Grid account with restricted scopes and Slack Connect guests.
