# DEC-20261218-f5de61 Removing a Vibez e-mail address does not depend on SMTP

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 39177c103).

**When** 2026-10-02

**What** Removing a contact address is a receipt-backed operation that never sends mail; a retired contact version can never be reused after its receipt is pruned, and replaying the removal never applies it again.

**Why** Removing an address must work while SMTP is down or the address is dead, and a delayed replay must not remove an address added back since.

**Where** `apps/server/src/email/removal.rs#begin` `apps/server/src/email/removal.rs#retire`

**Tests** `apps/server/src/email/removal/tests.rs`

**Evidence** Commit 39177c103.

**Revisit** If address removal must be confirmed from the old address.
