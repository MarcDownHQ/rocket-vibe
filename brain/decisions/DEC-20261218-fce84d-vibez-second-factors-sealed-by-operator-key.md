# DEC-20261218-fce84d Vibez second-factor secrets are sealed by the operator key and fail closed

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 9e6815180).

**When** 2026-10-01

**What** TOTP secrets, email-factor codes and their receipts are sealed with AES-256-GCM-SIV under a 32-byte key read from `VIBEZ_AUTH_KEY_FILE`, which must be mode 600; without the key no second factor can be enrolled or used, and losing it locks TOTP accounts out rather than letting them in. Installed factor profiles are independent but share one bag of ten backup codes, and enrolling or retiring a factor returns a device-bound receipt.

**Why** A database dump alone must not yield working second factors, and a misconfigured key must never degrade an account to password-only.

**Where** `apps/server/src/factor_crypto.rs#AuthKey` `apps/server/src/factor_crypto.rs#unavailable` `apps/server/src/factors.rs#enable` `apps/server/src/factors.rs#verify_code` `apps/server/src/factors/profiles.rs#contact_mutable` `apps/server/src/factors/email_settings.rs#change`

**Tests** `apps/server/tests/factors.rs` `apps/server/src/factors/profiles/tests.rs` `apps/server/src/factor_crypto.rs` (inline tests on the key file mode)

**Evidence** Commits 9e6815180 (factors.rs, factor_crypto.rs), 61a6fe9c7 (profiles), b8874627c (email factor settings). brain/architecture/server.md, Process table and section Accounts and sessions.

**Revisit** If the key must rotate (a re-sealing migration would be needed) or factors move to a hardware security module.
