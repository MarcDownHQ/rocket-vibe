# DEC-20270101-5df04e Teams call lease

**Kind** Rule

**Status** active

**Who** The maintainer asked for reliable Teams calls. The implementing agent chose the retry intervals and how to interpret failed requests.

**When** 2027-01-01

**What** Retry the broker poll until the call ends. Wait 1, 2, 4 and then 5 seconds after consecutive failures, reset on success and return to the initial subscription address after 404 or 410. Check the call leg on reconnect by registering a changed address or sending a keep-alive. A 404 or 410 from the current leg ends the call as a remote end without sending leave. Ignore replies for a superseded leg. A conversation notification failure alone never ends a call.

**Why** Six consecutive failures used to stop renewal permanently. The call could also stay open after the other side hung up if the end push was lost. The leg can change during a request, so the old leg no longer tells us whether the call is running.

**Where** `apps/desktop/crates/rv-core/src/teams_call/running.rs#hold_subscription`, `apps/desktop/crates/rv-core/src/teams_call/running.rs#renewed`, `packages/provider-teams/src/running.ts#RunningCall`.

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`, `packages/provider-teams/src/running.test.ts`.

**Evidence** Local scripted calls cover two and ten missed polls, an expired continuation, a missing leg, a delayed refusal after replacement and recovery after transient errors. The earlier live observation of media loss without a lease is recorded in [native calls](../architecture/native-calls.md). Returning to the first address is an assumption pending live confirmation.

**Revisit** Check long calls and missed end notifications against a live Teams tenant, especially if a continuation expires or the service reports a missing leg during a move.
