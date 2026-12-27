# DEC-20261227-b20202 Web batch quote redaction

**Kind** Rule

**Status** active

**Who** The implementing agent chose the batch-local ordering and traversal to reduce sync costs while preserving the existing quote privacy rules.

**When** 2026-12-27

**What** Record each source's last invalidation and each accepted quote refresh relative to those invalidations. Redact nested references once per synchronous batch, including any applied prefix on failure. Standalone writes and room withdrawals still redact immediately.

**Why** A scan for every edit repeatedly copies the same quotes. Tracking order lets a later refresh restore an excerpt without reviving anything invalidated again. Tracking only the current batch accommodates mutable messages and snapshot replacements without retaining an index.

**Where** `apps/web/src/store.ts#QuoteInvalidations` `apps/web/src/store.ts#mergeMessage` `apps/web/src/store.ts#batch` `apps/web/src/store.ts#redactQuotes`

**Tests** `apps/web/tests/model.test.ts` `apps/web/scripts/bench-quote-invalidation.mjs`

**Evidence** The original model in 6eda44807 scanned the cache on each invalidation. The [paired benchmark](../architecture/web-client.md#quote-invalidation) compares complete snapshots against 8a4ea10fd and measures time and allocation traffic.

**Revisit** If batch processing becomes asynchronous or consumers need to observe intermediate message writes, flush before exposing state.
