# DEC-20270102-4e4b1d Media negotiation when Teams moves a call

**Kind** Rule

**Status** active

**Who** Implementer choice for the native Teams call controllers.

**When** 2027-01-02

**What** Give each local media offer separate answer and rejection callbacks under the same endpoint. Retire both when a Teams offer takes precedence. Continue to accept replies on the shared leg address while a local offer is pending. A media description refused with 406 can be sent again on the current link for up to 30 seconds. Keep the existing five-conflict limit for 491 and stop on permanent refusals.

**Why** Delayed replies can otherwise replace the new media format or reject the next screen share. During a move the media server can temporarily refuse descriptions even when it will accept them on the new leg. A time limit bounds retries across address updates and slow responses.

**Where** `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `packages/provider-teams/src/running.ts`.

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `packages/provider-teams/src/running.test.ts`.

**Evidence** Synthetic Teams requests exercise old replies while a newer offer is pending, the format used by the next offer, and description retries through a partial link update.

**Revisit** Verify the callback chosen by Teams and the refusal duration during a live move. A reply delivered to the shared leg address has no per-offer identifier.
