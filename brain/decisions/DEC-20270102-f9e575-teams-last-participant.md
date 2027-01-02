# DEC-20270102-f9e575 Tell the last person in a hosted Teams one-to-one call

**Kind** Rule

**Status** active

**Who** The maintainer requested a notice when a hosted one-to-one call empties. The implementing agent chose an in-call status and retained the connection.

**When** 2027-01-02

**What** Show the notice only after a remote person was present and the accepted Teams roster loses its last remote person. Clear it on rejoin. Ignore bots and preserve presence when an update only contains details.

**Why** A server can keep the connection open after the other participant leaves. An empty roster at startup cannot establish a departure.

**Where** `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/src/voice.rs`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/ui/messages.ts`, `crates/rv-teams/src/calling.rs`, `packages/provider-api/src/calls.ts`, `packages/provider-teams/src/calling.ts`, `packages/provider-teams/src/running.ts`

**Tests** `packages/provider-teams/src/running.test.ts`, `apps/desktop/crates/rv-core/tests/teams_call.rs`

**Evidence** The fake calling services move a direct call to hosted media, deliver roster changes, remove the last person and bring someone back. A live Teams call remains unverified.

**Revisit** If live Teams reports departures outside the roster or a different handover changes how a one-to-one call is identified.
