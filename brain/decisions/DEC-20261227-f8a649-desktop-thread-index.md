# DEC-20261227-f8a649 Desktop thread index

**Kind** ADR

**Status** active

**Who** The implementation agent chose the index for the desktop database performance work.

**When** 2026-12-27

**What** Append a migration creating `messages_thread_rid_ts` on `messages(thread_id, rid, ts)` for rows where `thread_id IS NOT NULL`. Preserve the existing queries and retention policy.

**Why** Thread reads and participation checks otherwise scan the account. Teams recounts probe a room for each possible root while holding the same connection lock that UI reads need. Leading with the thread ID supports lookups without a room, and the room and timestamp cover reply counts and last or unread reply times.

**Where** `apps/desktop/crates/rv-core/src/store.rs#MIGRATIONS`

**Tests** `apps/desktop/crates/rv-core/src/store/tests/maintenance.rs#thread_index_retries_after_a_full_database_or_an_unrecorded_build`, `apps/desktop/crates/rv-core/src/store.rs#existing_thread_replies_are_indexed_and_replayed_once`, `apps/desktop/crates/rv-core/src/store/tests/thread_bench.rs#thread_index_costs`

**Evidence** SQLite 3.54.1 query plans changed from account scans to primary key and thread index searches. All three correlated recount probes used the covering index. In a WAL fixture with 1,000 rooms of 500 messages and 20% replies, the median of five warm SQL recounts fell from 22.63 ms to 0.19 ms. The index used 2,875,392 additional bytes on a 131,268,608 byte database.

**Revisit** Recheck plans, storage and replay times if reply density, retention or thread queries change.

**Alternatives** The room and time index cannot seek by thread alone. A full thread index would also store ordinary messages. A separate aggregate table would need maintenance on replay, edits, deletions and retention.

**Consequences** Each account builds the index once on open. Reply writes maintain an extra index. Dropping it in a later migration would leave message data intact.

## Reproduce with the desktop store

From `apps/desktop`, run `scripts/build.sh`. Run the rv-core unit test executable printed beside `Running unittests src/lib.rs` with `--ignored --nocapture --exact store::tests::thread_bench::thread_index_costs`.

The test seeds a temporary WAL database with two replies per ten messages, first without the index, then runs the migration statement on those same rows. It measures 10 rooms of 100 messages, 20 rooms of 5,000 and 1,000 rooms at the 500-message retention limit. Each time is the median of five runs after a warm-up. `part` checks an absent author, `thread` reads three messages and `room` reads the last 50 visible messages. `recount` updates an already counted room. `write` replays 100 existing messages in one transaction. `reconnect` also recounts that room in the transaction. The size delta counts database pages and excludes WAL files. Timings depend on the machine and carry no pass threshold.
