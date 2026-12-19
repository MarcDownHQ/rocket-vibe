# DEC-20261218-58eab3 Mattermost and kChat go through the generic sync path

**Kind** Rule

**Status** active

**Who** unknown, recorded in bed874534.

**When** 2026-10-08

**What** Mattermost and kChat are translated into the neutral rows and reuse SyncEngine, the stores and the screens; Vibez keeps its own branch because its journal is applied atomically.

**Why** Their model (channels, memberships, posts, a socket pushing the account's events) maps onto Rocket.Chat's, so one translator is enough.

**Where** `apps/mobile/providers/mattermost/translator.ts`; `packages/provider-api/src/sync.ts#SyncEngine`; `apps/desktop/crates/rv-core/src/mattermost/translate.rs`. `apps/desktop/crates/rv-core/src/mattermost/mod.rs` `apps/desktop/crates/rv-core/src/mattermost/directory.rs` `apps/desktop/crates/rv-core/src/mattermost/categories.rs`

**Tests** `apps/mobile/providers/mattermost/translator.test.ts`; `apps/desktop/crates/rv-core/tests/mattermost.rs`; `apps/mobile/providers/mattermost/testing.ts`.

**Evidence** Moved from brain/decisions.md, section 'Other servers'.

**Revisit** If a Mattermost feature cannot be expressed in the neutral rows.
