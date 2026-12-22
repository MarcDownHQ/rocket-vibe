# DEC-20261218-6fe164 Login quota keys on the typed identifier

**Kind** Rule

**Status** active

**Who** Unknown who chose; the legacy entry names no one. Implemented in 3490a088c.

**When** 2026-10-12

**What** The per-identifier login window keys on the normalized address or the username as typed, never on the account it resolves to, so an account has two per-identifier windows (username and address) beside the per-client window and the instance's Argon2 slots.

**Why** A window keyed on the resolved account would let a 429 tell which account an address belongs to, undoing the enumeration resistance of email sign-in (DEC-20261218-1d64c3).

**Where** `apps/server/src/auth.rs#password_login`, `apps/server/src/limits.rs#login_attempt`, `apps/server/src/limits.rs#auth_attempt`

**Tests** `apps/server/tests/server.rs` covers the login 429 and its Retry-After

**Evidence** Moved from brain/decisions.md, section 'Signing in with a verified email address (2026-10-12)'. Implemented in 3490a088c. No dedicated test checks that an address and its username count separately.

**Revisit** When the login limiter gains an account-level window or changes its keys.
