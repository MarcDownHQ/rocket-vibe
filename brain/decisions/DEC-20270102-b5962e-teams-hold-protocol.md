# DEC-20270102-b5962e Teams hold and resume signalling

**Kind** Rule

**Status** active

**Who** Implementer choice for the Teams calling providers.

**When** 2027-01-02

**What** Keep Hold and Transfer addresses independently on the call leg. Begin a local hold only for a connected pair with a Hold address. Recheck eligibility and read the current address after media has stopped. Accept a Resume address only from a successful Hold reply and keep it through failed resumes. Queue at most one Resume. Match HTTP results to the outstanding request and ignore completion pushes. A failed Hold keeps the call silent until an explicit return or a successful retry and resume.

**Why** A move can change just one address. A late completion may belong to a previous hold. Reopening media on a failed or stale request could transmit unexpectedly.

**Where** `crates/rv-teams/src/calling.rs`, `crates/rv-teams/src/calling/hold.rs`, `crates/rv-teams/src/service.rs`, `packages/provider-teams/src/calling.ts`, `packages/provider-teams/src/hold.ts`, `packages/provider-teams/src/client.ts`. The source inventory follows these paths in `docs/protocol/rocketchat-inventory.json` and `docs/protocol/rocketchat-inventory.md`.

**Tests** `crates/rv-teams/src/calling/tests/hold.rs`, `packages/provider-teams/src/hold.test.ts`, `packages/provider-teams/src/calling.test.ts`.

**Evidence** Matching synthetic replies and pushes in both providers cover partial address updates, refused and malformed replies, retries, duplicate actions, hang-up and stale results.

**Revisit** Verify against live one-to-one Teams calls once the call controllers and controls use this protocol.
