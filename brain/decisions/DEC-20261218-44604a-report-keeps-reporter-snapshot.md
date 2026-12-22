# DEC-20261218-44604a A report keeps the text the reporter saw

**Kind** Rule

**Status** active

**Who** The review of the administration branch decided.

**When** 2026-10-08

**What** Each Vibez report stores the message text at report time and the admin reads the newest reporter's snapshot, not the live message; open reports are capped at 200 per reporter.

**Why** An author must not be able to edit a reported message into something harmless before an admin looks, the snapshot is exactly what the reporter chose to disclose, and the cap stops reporting from flooding administrators.

**Where** `apps/server/src/admin.rs#replace_report`; `apps/server/src/admin.rs#OPEN_REPORTS`.

**Tests** `apps/server/tests/admin.rs` (reports_keep_what_the_reporter_saw_and_are_bounded).

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Added in f184e62ce.

**Revisit** If administrators need the message's edit history rather than one snapshot.
