# DEC-20261218-ef2521 Folded room-list sections belong to an account

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-12

**What** Every app keys folded sections by server and user, never by display name or rail position; each account starts once from the device-wide folds of earlier versions, which are then deleted, and a removed account's folds go with it.

**Why** Each server has its own sections and categories, so folding Channels on one must not fold it on another.

**Where** `apps/desktop/crates/rv-core/src/collapsed_sections.rs#account`; `apps/desktop/crates/rv-core/src/server_rail.rs#key`; `apps/mobile/ui/collapsedSections.ts#toggleCollapsedSection`; `apps/mobile/ui/homeSections.ts#foldAccount`; `apps/web/src/folds.ts#adoptFolds`; `apps/mobile/app/index.tsx`.

**Tests** `apps/desktop/crates/rv-core/src/collapsed_sections.rs` unit tests; `apps/mobile/ui/homeSections.test.ts`; `apps/web/tests/folds.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Recorded in 254622f5f.

**Revisit** If folds should sync across devices.
