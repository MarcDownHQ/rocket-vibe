# DEC-20261218-5f90b2 An uncertain upload confirm is checked ten times

**Kind** Rule

**Status** active

**Who** The maintainer decided, from the 2026-11 review.

**When** 2026-11-30

**What** A desktop Rocket.Chat `rooms.mediaConfirm` that may have been delivered is never replayed on its own: ten room reads that miss the file (offline passes not counted) end it as "Delivery could not be confirmed"; a confirm whose connection never opened is resent; Retry reads the room first and sends again only when the file is absent.

**Why** Replaying a confirm duplicates the message or answers `invalid-file` (probed 2026-07-29), but checking forever left rows in "Checking delivery" for good. A count rather than a deadline still gives a laptop asleep or offline for an hour its checks once back.

**Where** `apps/desktop/crates/rv-core/src/uploads.rs#CONFIRM_CHECKS` `apps/desktop/crates/rv-core/src/store.rs`

**Tests** `apps/desktop/crates/rv-core/tests/uploads.rs`

**Evidence** Moved from brain/decisions.md, section 'An uncertain upload confirm is checked ten times, then left to the user (2026-11-30)'. Commit 058f872d6. Mobile keeps its own local dedup without this bound.

**Revisit** If Rocket.Chat gives `rooms.mediaConfirm` an idempotent answer.
