# DEC-20261218-533f98 Slack room search uses Slack's own search

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in f1100377e.

**When** 2026-10-15

**What** Searching one room's messages on a Slack account asks Slack's `search.messages` scoped by its `in:<#channel>` modifier, and the results are rendered from the response.

**Why** The device holds only the recent window of each room, so a local search would miss most of the history.

**Where** `packages/provider-slack/src/search.ts#searchSlackMessages`

**Tests** `packages/provider-slack/src/search.test.ts`

**Evidence** Commit f1100377e. No legacy decision entry.

**Revisit** If Slack restricts `search.messages` for session tokens.
