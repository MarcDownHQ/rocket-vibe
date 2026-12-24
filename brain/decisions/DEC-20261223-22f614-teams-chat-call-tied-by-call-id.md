# DEC-20261223-22f614 A Teams chat call's end finds its start by the call id

**Kind** Rule

**Status** active

**Who** The maintainer reported a finished chat call keeping its Join card (2026-12-23); an agent chose the lookup.

**When** 2026-12-23

**What** In a chat the end event replies to nothing, so it is drawn in the place of the start carrying the same `<callId>`. A page's calls are learned before any is drawn, in either order. When the start was read in an earlier session, the end takes the room's latest call still running in the store, begun in the day before. An end whose start is nowhere keeps a row of its own.

**Why** Tied only by a reply, as in a channel, the running card stayed with its Join button for good and the end added a second row.

**Where** `crates/rv-teams/src/translate.rs#learn_calls` `crates/rv-teams/src/translate.rs#startless_call` `apps/desktop/crates/rv-core/src/store.rs#running_call` `apps/desktop/crates/rv-core/src/teams/sync.rs#prepare` `packages/provider-teams/src/translate.ts#learnCalls` `packages/provider-teams/src/sync.ts#learnCalls` `packages/provider-api/src/sync.ts#runningCall` `apps/mobile/db/store.ts#runningCall` `apps/mobile/db/upserts.ts#RUNNING_CALL`

**Tests** `crates/rv-teams/tests/messages.rs` `apps/desktop/crates/rv-core/tests/teams.rs` `packages/provider-teams/src/messages.test.ts` `apps/mobile/db/upserts.test.ts`

**Evidence** The start's `callId` was seen live in a channel; the end of a chat call carrying it is read from other clients' code and is unverified live.

**Revisit** If a chat call's end turns out not to carry the id.
