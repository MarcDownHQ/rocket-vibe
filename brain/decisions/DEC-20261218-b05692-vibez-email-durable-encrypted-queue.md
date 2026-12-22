# DEC-20261218-b05692 Vibez e-mail leaves through a durable encrypted queue

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 8192acff7).

**When** 2026-10-01

**What** Verification, recovery and factor e-mails are enqueued encrypted in PostgreSQL, claimed briefly under a fenced lease, sent outside every business lock, and after an ambiguous SMTP outcome retried with the original sealed payload; a factor code's resend reuses the challenge's original sealed code and never extends the challenge, and recovering a receipt never enqueues again.

**Why** An SMTP outage or a crash must neither lose a code nor send two different valid codes, and holding account locks during network I/O would stall sign-in.

**Where** `apps/server/src/email_delivery.rs#enqueue` `apps/server/src/email_delivery.rs#drain` `apps/server/src/factors/email_delivery.rs#resume` `apps/server/src/factors/email_delivery/worker.rs#drain` `apps/server/src/email_recovery/worker.rs#drain`

**Tests** `apps/server/src/factors/email_delivery/tests.rs` `apps/server/src/email_recovery/tests.rs`

**Evidence** Commits 8192acff7 (email_delivery.rs), b8874627c (factor e-mail delivery), be42f8541 (recovery worker). brain/architecture/server.md, section Process.

**Revisit** If an external transactional e-mail API replaces SMTP.
