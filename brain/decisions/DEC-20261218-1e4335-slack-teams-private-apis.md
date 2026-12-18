# DEC-20261218-1e4335 Slack and Teams are reached through their session APIs

**Kind** Rule

**Status** active

**Who** unknown, recorded in bed874534.

**When** 2026-10-08

**What** The Slack and Teams providers use the services' private, session-based APIs rather than their official bot or app APIs.

**Why** The official APIs deliver real time and push to a server the app would have to run, never to a phone; only the session APIs feed a device directly.

**Where** `crates/rv-slack/src/lib.rs`; `crates/rv-teams/src/lib.rs`; `packages/provider-slack/src/index.ts`; `packages/provider-teams/src/index.ts`.

**Tests** `crates/rv-teams/tests/feedback.rs`; `.github/workflows/providers.yml`; `docs/protocol/slack-session-evidence.json` (redacted record of the 2026-10-08 Slack session investigation).; `packages/provider-teams/src/feedback.test.ts`; `packages/provider-slack/src/index.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Other servers'.

**Revisit** If either service offers push to client devices through an official API.
