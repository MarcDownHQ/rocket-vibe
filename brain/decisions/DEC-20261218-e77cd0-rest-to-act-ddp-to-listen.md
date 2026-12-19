# DEC-20261218-e77cd0 REST to act, DDP to listen

**Kind** ADR

**Status** active

**Who** The maintainer.

**When** 2026-07-10

**What** Every Rocket.Chat action goes over REST; DDP is used only to listen (connect, login, sub, unsub), and login is the only DDP method still called.

**Why** DDP method calls are deprecated in Rocket.Chat 8.0 and removed in 9.0; login stays because a sub on an unauthenticated socket gets nosub.

**Where** `apps/mobile/lib/ddp.ts#ClientDdp`; `apps/desktop/crates/rv-core/src/ddp.rs`; `packages/provider-api/src/ddp.ts`. `apps/desktop/crates/rv-core/src/rocketchat/mod.rs` `apps/desktop/crates/rv-core/src/rocketchat/actions.rs`

**Tests** `apps/mobile/lib/ddp.test.ts`; `apps/desktop/crates/rv-core/tests/ddp.rs`. `apps/desktop/crates/rv-core/tests/channels.rs`

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Listening-only DDP client 795b9fab1 (2026-07-10).

**Revisit** When Rocket.Chat 9.0 changes the realtime API.

**Alternatives** Calling DDP methods as the official client historically did.

**Consequences** Features only reachable by a DDP method (per-thread read, Rocket.Chat's direct-call ringing) are built another way or left out.
