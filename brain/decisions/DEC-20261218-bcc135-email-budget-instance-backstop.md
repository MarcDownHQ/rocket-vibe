# DEC-20261218-bcc135 The e-mail budget keeps an instance-wide backstop, counted last

**Kind** Rule

**Status** active

**Who** The maintainer decided, following the abuse-limit decision.

**When** 2026-12-01

**What** Outbound e-mail keeps one instance-wide window (`emails_per_minute`, 120 by default, set by administrators or `vibez set-instance`) counted after the account, address and client windows, so a request they refuse never spends it; the operator CLI refuses and the Rocket.Chat import skips and counts memberships past the 500-room cap.

**Why** Unlike sign-in, e-mail protects something outside the server, the SMTP provider's sending limits and reputation, so an absolute net stays but is sized by the operator; counting it last means distributed senders cannot drain it with requests a narrower limit already turned away. One crowded account must not cost a whole imported room its history.

**Where** `apps/server/src/mail_admission.rs#admit` `apps/server/src/bots.rs#EMAILS_PER_MINUTE_MAX` `apps/server/migrations/0070_email_budget.sql` `apps/server/src/main.rs` `apps/server/src/rocketchat_import/rooms.rs` `apps/web/src/instance-limits.ts#EMAILS_PER_MINUTE_MAX` `apps/web/src/ui/admin-dashboard.tsx#Limits` `apps/mobile/lib/instanceLimits.ts#emailsPerMinute`

**Tests** `apps/server/src/mail_admission/tests.rs` `apps/desktop/crates/rv-core/tests/native_bots.rs` `apps/web/tests/instance-limits.test.ts` `apps/mobile/lib/instanceLimits.test.ts`

**Evidence** Moved from brain/decisions.md, section 'The e-mail budget keeps an instance-wide backstop, counted last (2026-12-01)'. Commit bd7d2d127.

**Revisit** If the SMTP provider offers its own per-sender throttling that makes the instance window redundant.
