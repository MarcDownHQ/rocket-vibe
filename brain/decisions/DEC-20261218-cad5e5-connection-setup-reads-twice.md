# DEC-20261218-cad5e5 Connection setup reads twice on purpose

**Kind** Rule

**Status** active

**Who** The 2026-07-25 audit decided to keep it.

**When** 2026-07-25

**What** setUpConnection reads before and after arming subscriptions, unconditionally.

**Why** The second read guarantees nothing falls between the first read and the subscription; making it conditional was rejected.

**Where** `apps/mobile/lib/connectionSetup.ts#setUpConnection`.

**Tests** `apps/mobile/lib/connectionSetup.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Implemented in f2cc089ed; marked do-not-touch in the audit 50c00dc20 (apps/mobile/WORKSTREAMS.md).

**Revisit** If the server offers a subscription that returns a consistent snapshot.
