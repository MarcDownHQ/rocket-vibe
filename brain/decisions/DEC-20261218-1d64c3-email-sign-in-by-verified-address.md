# DEC-20261218-1d64c3 Sign in with a verified email address

**Kind** ADR

**Status** active

**Who** Unknown who asked for it; the legacy entry names no requester. Implemented in 3490a088c.

**When** 2026-10-12

**What** On a Vibez server the sign-in identifier is the username or, when it contains `@`, an account's verified address normalized like every contact (domain lower-cased, local part as typed). The `account_emails.sign_in` flag under a partial unique index lets one address sign in to at most one account; migration 0062 keeps earlier duplicates as contacts and removes sign-in from every side; a second account claiming a held address is refused (`email_address_taken`) only at confirmation, after its code matched; unknown, pending, disabled and ambiguous addresses fail exactly like a wrong password, after the same dummy Argon2 hash. Password recovery, the email recovery request and invitations keep taking the username.

**Why** An address must name one account and the route must reveal no account: refusing at verification start would let any signed-in account probe addresses, while refusing after the code matched tells only the mailbox's reader. The migration cannot pick a winner among duplicates because an email factor may hang on either row. Recovery and invitations stay on the username because their durable client vaults are keyed on it.

**Alternatives** Refuse a taken address when verification starts (leaks ownership to any signed-in account); let a duplicate address sign in and pick one account (ambiguous, a factor may hang on the other row); username-only sign-in.

**Consequences** A pre-existing duplicate address signs in nowhere until one owner changes it; the mailbox's reader learns the address is taken; the login limiter sees two identifiers per account (see DEC-20261218-6fe164).

**Where** `apps/server/src/auth.rs#password_login`, `apps/server/src/email.rs#confirm`, `apps/server/src/email.rs#taken`, `apps/server/src/mail.rs#normalized_address`, `apps/server/migrations/0062_email_sign_in.sql`

**Tests** `apps/server/src/email/tests.rs` (a_verified_address_signs_in_with_its_domain_in_any_case, a_pending_or_disabled_address_never_signs_in, a_verified_address_belongs_to_one_account)

**Evidence** Moved from brain/decisions.md, section 'Signing in with a verified email address (2026-10-12)'. Implemented in 3490a088c (2026-10-12), which added migration 0062.

**Revisit** When recovery or invitation vaults stop being keyed on the username, or when an account may hold several sign-in addresses.
