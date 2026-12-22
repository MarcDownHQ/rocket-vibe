# DEC-20261218-45e427 Native E2EE is on by default before its independent review

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-06

**What** The Vibez server advertises native end-to-end encryption unless the operator sets `VIBEZ_E2EE=false`; the opt-in preview flag and the mobile experimental notice are gone.

**Why** RFC 0002 planned activation only after an independent review; the owner activated it on the internal review, the test suites, CI qualification of the three apps and real use, accepting the review's open items as risks.

**Where** `apps/server/src/main.rs#VIBEZ_E2EE`; `apps/server/src/lib.rs`.

**Tests** `apps/server/tests/server.rs`.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Recorded in 2c0badeea; accepted risks in docs/rfcs/0002-e2ee-native.md (Activation) and docs/protocol/E2EE_REVIEW.md.

**Revisit** When the independent review reports.
