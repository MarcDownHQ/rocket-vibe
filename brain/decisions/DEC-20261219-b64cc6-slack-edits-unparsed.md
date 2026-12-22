# DEC-20261219-b64cc6 Slack edits are sent with parse=none

**Kind** Rule

**Status** active

**Who** The coordinator passed on an upstream review finding (2026-12-19); the implementing agent applied it.

**When** 2026-12-19

**What** `chat.update` carries `parse=none`, so the mrkdwn the app writes (`<@U…>`, `<!channel>`, `<url|label>`) is kept as written.

**Why** Slack parses an edit's text like a client message by default, unlike `chat.postMessage`, so an edited mention or link was parsed a second time.

**Where** `crates/rv-slack/src/service.rs#edit` `packages/provider-slack/src/actions.ts`

**Tests** `apps/desktop/crates/rv-core/tests/slack.rs` `packages/provider-slack/src/actions.test.ts`

**Evidence** Upstream reference client behaviour reported on 2026-12-19; not probed against a workspace.

**Revisit** If Slack changes `chat.update`'s default parsing.
