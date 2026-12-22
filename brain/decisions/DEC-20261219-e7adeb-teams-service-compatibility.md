# DEC-20261219-e7adeb Teams registrations, tenant emoji, edits and YouTube cards

**Kind** Rule

**Status** active

**Who** The maintainer requested the upstream discrepancies be resolved. The implementing agent chose the protocol checks and fallbacks.

**When** 2026-12-19

**What** Renew the registration on each socket every 40 minutes, bounded by the allocation and an hour. Retain the tenant emoji id per account. Rebuild editable message metadata and keep files and relevant previews. For a YouTube URL, ask only the enabled extension entitled in that chat. Give it two seconds, then use the existing preview path.

**Why** The two endpoints have different delivery roles. The visible name cannot identify a custom reaction on the wire. An edit replaces message content and a native card needs both an attachment and an inline reference.

**Where** `apps/desktop/crates/rv-core/src/session.rs` `apps/mobile/app/message-actions.tsx` `crates/rv-teams/src/live.rs` `crates/rv-teams/src/previews.rs` `crates/rv-teams/src/service.rs` `crates/rv-teams/src/translate.rs` `packages/provider-teams/src/client.ts` `packages/provider-teams/src/index.ts` `packages/provider-teams/src/outbox.ts` `packages/provider-teams/src/translate.ts` `packages/provider-teams/src/trouter.ts`

**Tests** `crates/rv-teams/src/live.rs` `crates/rv-teams/src/previews.rs` `crates/rv-teams/src/service.rs` `packages/provider-teams/src/provider.test.ts`

**Evidence** Clean-room comparison with danieldaeschle/rusty-teams at ebb5d844 and the Teams web extension flow. Fixture checks cover card binding and fallback. The captured tenant had no custom emoji. A live card send remains unverified.

**Revisit** Check a tenant with a nonempty catalogue and inspect a web recipient after an authorized test send.
