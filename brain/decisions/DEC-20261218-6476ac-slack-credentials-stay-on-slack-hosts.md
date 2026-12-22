# DEC-20261218-6476ac Slack credentials reach only Slack's own hosts and listed methods

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in fe4874982 (mobile client) and ff096e837 (desktop REST dialect).

**When** 2026-10-09

**What** A Slack account's xoxc token and d cookie go only to the fixed Slack API origin, to the web client's origin for Quip's canvas paths, and to `wss:` message servers on Slack's own hosts; the desktop dialect refuses before any request every Web API method and canvas path not on its lists, so no path meant for another server can reach Slack with them.

**Why** The session pair is a full browser login with no scope: one wrong URL would hand it to a third party, and an allowlist makes every new call a deliberate change.

**Where** `crates/rv-provider/src/rest/slack.rs#METHODS` `crates/rv-provider/src/rest/slack.rs#CANVAS_PATHS` `crates/rv-provider/src/rest/slack.rs#file_host` `packages/provider-slack/src/client.ts#SlackClient` `packages/provider-slack/src/client.ts#rtmUrl`

**Tests** `crates/rv-provider/src/rest/slack.rs` `packages/provider-slack/src/client.test.ts`

**Evidence** Commits fe4874982 (Slack Web API client in session mode), ff096e837 (`RestClient::slack`). No legacy decision entry; the rule is stated in both modules' doc comments.

**Revisit** If Slack moves its API or message servers to other hosts, or an app needs a method outside the list.
