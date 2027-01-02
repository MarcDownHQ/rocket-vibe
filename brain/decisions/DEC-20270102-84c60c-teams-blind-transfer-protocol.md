# DEC-20270102-84c60c Teams blind transfer protocol

**Kind** Rule

**Status** active

**Who** Implementer choice for the Teams calling providers.

**When** 2027-01-02

**What** Prepare a blind transfer only for a connected peer on confirmed local hold. Use the current leg's trusted Transfer address and a different work account. Omit the topic and replacement details. Give every attempt fresh callbacks. Wait up to 30 seconds for acceptance, then up to 60 seconds for completion. Count only numeric zero as a successful completion. If the original peer leaves after acceptance, treat the handoff as complete. Leave media and hold state to the call controller.

**Why** Acceptance means the peer started calling. A failure can still follow, so the original call must remain held for a retry or explicit Resume. Retries must ignore pushes and HTTP failures from previous attempts. A timeout after acceptance leaves the result unknown.

**Where** `crates/rv-teams/src/calling.rs`, `crates/rv-teams/src/calling/transfer.rs`, `packages/provider-teams/src/calling.ts`, `packages/provider-teams/src/transfer.ts`. Updated source inventory in `docs/protocol/rocketchat-inventory.json` and `docs/protocol/rocketchat-inventory.md`.

**Tests** `crates/rv-teams/src/calling/tests/transfer.rs`, `packages/provider-teams/src/transfer.test.ts`.

**Evidence** Synthetic callbacks and controlled timestamps in both providers cover target validation, the request body, failures, deadlines, retries and late pushes across calls.

**Revisit** Verify the empty call details, forwarding, timing and original call teardown with three test accounts before relying on live transfer.
