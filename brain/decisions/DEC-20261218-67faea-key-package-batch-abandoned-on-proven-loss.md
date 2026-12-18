# DEC-20261218-67faea A key-package batch is abandoned only on proven loss

**Kind** Rule

**Status** active

**Who** The maintainer decided, from the 2026-11-29 security review.

**When** 2026-11-30

**What** A pending key-package publication is abandoned, its private keys destroyed, only when the server answered 404 for its operation and the retry fails with Expired, Consumed or Changed, or the batch names another device revision; any other status, a timeout or a revocation keeps the batch.

**Why** Waiting forever for a receipt let one dead batch block every later one and leave the device uninvitable. The 404 proves the server never accepted it, the worker's dispatch lock rules out a POST still in flight, and the server would refuse those packages anyway.

**Where** `crates/rv-crypto/src/packages.rs#abandon_pending` `crates/rv-crypto/src/packages.rs#abandon`

**Tests** `crates/rv-crypto/src/packages/tests.rs` `crates/rv-crypto/src/packages/delivery_tests.rs`

**Evidence** Moved from brain/decisions.md, section 'A key-package batch is abandoned only on proven loss (2026-11-30)'. Commit 5ece42f8f.

**Revisit** If the server starts keeping a durable record of refused publications.
