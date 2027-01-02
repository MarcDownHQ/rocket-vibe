# DEC-20270102-04922f Desktop Teams transfer controller

**Kind** Rule

**Status** active

**Who** Implementer choice for the desktop equivalent of DEC-20270102-12ec3e using DEC-20270102-84c60c.

**When** 2027-01-02

**What** Expose blind transfer actions and status through the voice controller for an eligible connected pair. Start Hold on opening the chooser. Require a confirmed hold, the same peer and the current leg at dispatch. Block Resume while awaiting acceptance or completion. Leave a failed or cancelled transfer held. Preserve a successful or unknown outcome when the original call ends.

**Why** Acceptance alone does not mean the target answered. A user must be able to recover after failure. The separate hang-up listener can observe a peer leaving before the hold loop has processed a preceding acceptance, so read outstanding callbacks in order up to the end of the leg.

**Where** `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-core/src/call_record.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/src/teams_call/running/hold.rs`, `apps/desktop/crates/rv-core/src/teams_call/running/transfer.rs`. The updated source inventory is in `docs/protocol/rocketchat-inventory.json` and `docs/protocol/rocketchat-inventory.md`.

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`.

**Evidence** Simulated Teams calls and the fake voice sidecar exercise the hold gate, callbacks, retries, hang-up and teardown.

**Revisit** Wire the desktop views and verify transfer with three test accounts, including unanswered calls and forwarding.
