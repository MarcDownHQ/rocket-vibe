# DEC-20261227-ef5403 Desktop retention room filter

**Kind** Rule

**Status** active

**Who** The maintainer requested measured runtime improvements. The implementation agent chose the two counts and the room filter.

**When** 2026-12-27

**What** Keep DEC-20261218-49f204. Use the existing room and timestamp index to count all rows by room before reading message bodies. Only rooms above the limit can need trimming. Count their confirmed rows to identify exactly which rooms to notify. Skip the delete when none qualify. For deletion, rank confirmed rows only in candidate rooms and keep the existing root exemption.

**Why** A room has a confirmed row past the limit exactly when its confirmed count exceeds that limit. Counting all rows first can include extra rooms with pending sends but cannot miss any. The second count avoids both false notifications and a sort to discover affected rooms. Roots still occupy a place even when protected from deletion.

**Where** `apps/desktop/crates/rv-core/src/store.rs#apply_retention`

**Tests** `apps/desktop/crates/rv-core/src/store/tests/maintenance.rs#retention_matches_an_independent_cut_across_mixed_rooms`, `apps/desktop/crates/rv-core/src/store.rs#retention_notifies_only_rooms_over_the_confirmed_quota_and_breaks_ties_by_id`, `apps/desktop/crates/rv-core/src/store.rs#retention_keeps_the_newest_and_spares_optimistic_rows_and_referenced_roots` and `apps/desktop/tests/retention.py`

**Evidence** Run `python3 apps/desktop/tests/retention.py` from the repository root with 00c48c835 in Git history. With SQLite 3.54.1 and 400 rooms of 500 messages, adding ten rows to 0, 4, 200 or 400 rooms gave median times of 259, 644, 505 and 593 ms before and 13, 56, 215 and 417 ms after. Seven paired runs followed a warm-up with identical surviving rowids, deletion counts and notified rooms. These are in-memory SQL timings, excluding commit and UI work.

**Revisit** Recheck the query plan if the room index, SQLite version or retention policy changes.
