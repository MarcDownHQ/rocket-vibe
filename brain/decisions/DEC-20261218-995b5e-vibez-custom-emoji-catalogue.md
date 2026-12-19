# DEC-20261218-995b5e Vibez custom emoji are one instance catalogue managed by administrators

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (migration 0033, commit 44f935a56).

**When** 2026-10-03

**What** Custom emoji form one revisioned instance-wide catalogue; administrators put an emoji as the raw image body (PNG, JPEG or GIF, at most 1 MiB) with comma-separated aliases, a taken name answers 409, and the catalogue never grants any room authority.

**Why** Emoji are shared vocabulary across rooms, so scoping or permissions per room would only fragment them, while a revision lets every client cache the catalogue.

**Where** `crates/rv-protocol/src/custom_emojis.rs#validate` `crates/rv-protocol/src/custom_emojis.rs#aliases` `apps/server/migrations/0033_custom_emojis.sql`

**Tests** `apps/server/tests/custom_emojis.rs`

**Evidence** Commit 44f935a56. brain/architecture/server.md, section What it serves.

**Revisit** If rooms or teams need private emoji.
