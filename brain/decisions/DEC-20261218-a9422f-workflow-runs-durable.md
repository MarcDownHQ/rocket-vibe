# DEC-20261218-a9422f A workflow run is durable and replay-safe

**Kind** Rule

**Status** active

**Who** unknown, chosen with RFC 0004 and recorded in a5d277c7b.

**When** 2026-10-08

**What** Each run keeps its own copy of the definition and saves its step and context after every step under a lease, and a message step posts with the operation id `wf-<run>-<step>`.

**Why** A restart then resumes the run, an edit never changes a run already started, and a step replayed after a crash is answered with the first post instead of posting twice.

**Where** `apps/server/src/workflows/engine.rs#operation`; `apps/server/src/workflows/engine.rs#save`; `apps/server/src/workflows/engine.rs#renew`.

**Tests** `apps/server/tests/workflows.rs` (a_wait_resumes_later_and_a_replayed_step_never_posts_twice).

**Evidence** Moved from brain/decisions.md, section 'Product scope'.

**Revisit** If runs must survive a definition migration that changes step semantics.
