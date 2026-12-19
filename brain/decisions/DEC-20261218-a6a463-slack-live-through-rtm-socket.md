# DEC-20261218-a6a463 Slack real time rides its RTM socket and actions wait for the echo

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in ddb99072b (mobile RTM), ff096e837 (desktop live) and b97732961 (actions).

**When** 2026-10-14

**What** A Slack account's live stream is the RTM socket named by `rtm.connect`, opened with the session cookie; it counts as connected only once Slack's `hello` arrives, liveness is Slack's own ping answered by a pong (two unanswered drop the socket), and `subscribe` only records interest since Slack pushes every event of the account. Single actions (edit, delete, react, mark read, pin, save for later) write no row themselves: the RTM echo rewrites the stored rows and a failed action leaves them as they were.

**Why** An `error` frame can follow a successful upgrade, so the upgrade proves nothing; letting the echo write keeps one path for changes made here and in Slack's own clients.

**Where** `packages/provider-slack/src/rtm.ts#SlackRtm` `crates/rv-slack/src/live.rs` `packages/provider-slack/src/actions.ts`

**Tests** `packages/provider-slack/src/rtm.test.ts` `crates/rv-slack/src/live.rs` `packages/provider-slack/src/actions.test.ts`

**Evidence** Commits ddb99072b, ff096e837, b97732961. No legacy decision entry; rule stated in rtm.ts and actions.ts doc comments.

**Revisit** If Slack retires RTM for session tokens, or the echo stops covering an action.
