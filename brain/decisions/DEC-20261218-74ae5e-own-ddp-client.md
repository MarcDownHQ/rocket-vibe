# DEC-20261218-74ae5e Our own DDP client, written from the spec

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-07-10

**What** The apps use a DDP client written from the DDP specification and never copy code from @rocket.chat/ddp-client.

**Why** @rocket.chat/ddp-client ships without a license field and with an Enterprise Edition LICENSE, and probably MIT is not a basis; a listening-only client is small.

**Where** `apps/mobile/lib/ddp.ts#ClientDdp`; `apps/desktop/crates/rv-core/src/ddp.rs`.

**Tests** `apps/mobile/lib/ddp.test.ts`; `apps/desktop/crates/rv-core/tests/ddp.rs`; `scripts/spike-ddp.mjs` (the step 1.7 spike that proved the realtime path against the local server).

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Implemented in 795b9fab1 (2026-07-10).

**Revisit** If @rocket.chat/ddp-client is published under a clear open-source license.
