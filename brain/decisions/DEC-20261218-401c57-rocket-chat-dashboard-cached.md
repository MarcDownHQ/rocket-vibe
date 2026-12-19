# DEC-20261218-401c57 The Rocket.Chat dashboard opens on cached figures

**Kind** Rule

**Status** active

**Who** The review of the administration branch decided.

**When** 2026-10-08

**What** The dashboard shows the stored `statistics` snapshot with its date and offers an explicit refresh (`refresh=true`); each figure is read independently so a missing permission leaves one figure unknown.

**Why** `refresh=true` inserts a statistics document and aggregates the whole workspace, too heavy for every opening; one failing figure should not fail the dashboard.

**Where** `apps/mobile/providers/rocketchat/admin.ts#overview`; `apps/desktop/crates/rv-core/src/admin.rs#overview`.

**Tests** `apps/desktop/crates/rv-core/tests/admin.rs`; `apps/mobile/providers/rocketchat/admin.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Probed on 8.5.1 (brain/architecture/rocket-chat-facts.md, statistics serves the last stored snapshot).

**Revisit** If Rocket.Chat makes statistics refresh cheap or incremental.
