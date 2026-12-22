# DEC-20261218-4167fc The star is Slack's saved for later

**Kind** Rule

**Status** active

**Who** Unknown who chose. Implemented in f1100377e (mobile) and a5c29e78c (desktop).

**When** 2026-10-15

**What** On Slack accounts the app's star maps to saved.add and saved.delete, so a message starred here shows in Slack's Later list and the other way round; since messages carry no saved flag, the apps keep the set of saved ids from saved.list.

**Why** Slack's own interface shows saved for later; the legacy stars API still answers but is invisible to the user in Slack.

**Where** `packages/provider-slack/src/saved.ts#SlackSaved`, `crates/rv-slack/src/service.rs#save`, `crates/rv-slack/src/service.rs#saved`

**Tests** `packages/provider-slack/src/actions.test.ts`, `apps/desktop/crates/rv-core/tests/slack.rs`

**Evidence** Moved from brain/decisions.md, section 'The star is Slack's saved-for-later (2026-10-15)'. Commits f1100377e and a5c29e78c.

**Revisit** When Slack retires saved.* or messages start carrying a saved flag.
