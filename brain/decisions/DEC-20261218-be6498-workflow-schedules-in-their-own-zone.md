# DEC-20261218-be6498 Workflow schedules fire in their own time zone

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 05d299d6f).

**When** 2026-10-08

**What** A workflow's schedule stores its IANA time zone and its next firing is computed in that zone, daylight saving transitions included, rather than in UTC or the server's zone.

**Why** "Every Monday at 9:00" must stay 9:00 for the people in that zone across clock changes and whatever zone the server runs in.

**Where** `apps/server/src/workflows/schedule.rs#next`

**Tests** `apps/server/src/workflows/schedule.rs` (days_weeks_and_hours_follow_the_zone)

**Evidence** Commit 05d299d6f (workflows, RFC 0004). docs/rfcs/0004-workflows.md.

**Revisit** If schedules must follow each member's own zone.
