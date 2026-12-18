# DEC-20261218-035876 Vibez server search covers authorized plaintext only

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 5916da883).

**When** 2026-10-03

**What** Server search is room-scoped, over the current plaintext and cards of messages the reader may see, with PostgreSQL's `simple` text configuration, paginated and bounded by its own budget, never writing the journal; its results are not a sync projection. Encrypted rooms are searched on the device.

**Why** The server cannot read encrypted rooms, and a language-specific configuration would stem a multilingual chat wrongly; a separate budget keeps search from starving message writes.

**Where** `apps/server/src/search.rs#messages` `apps/server/src/search.rs#files` `crates/rv-protocol/src/search.rs`

**Tests** `apps/server/tests/room_reads.rs` (search_plaintext_is_room_scoped_paginated_and_tracks_edits_and_deletion, search_is_bounded_has_an_independent_budget_and_never_writes_journal)

**Evidence** Commit 5916da883; migration 0029_message_search.sql. docs/protocol/SEARCH.md.

**Revisit** If cross-room search or language-aware ranking is wanted.
