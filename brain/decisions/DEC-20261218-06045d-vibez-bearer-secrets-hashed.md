# DEC-20261218-06045d Vibez stores bearer secrets only as hashes

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent with the server bootstrap (commit 7a3fa5b4d).

**When** 2026-09-30

**What** Session tokens, invitation tokens and operator recovery codes are 32 random bytes handed to their holder once; the database keeps only their SHA-256 (`auth::hash_token`) and metadata, and a claim looks the hash up.

**Why** A database dump or backup must not let anyone sign in, accept an invitation or recover an account.

**Where** `apps/server/src/auth.rs#hash_token` `apps/server/src/admin_invitations.rs#create` `apps/server/src/recovery.rs#issue` `apps/server/src/recovery.rs#accept`

**Tests** `apps/server/tests/invitations.rs` `apps/server/tests/recovery.rs`

**Evidence** Commits 7a3fa5b4d (tokens), 4c6371d80 (invitations), f9e4e8bf9 (recovery.rs), 027cb9ff5 (admin_invitations.rs: "only hashes and metadata are persisted"). brain/architecture/server.md, section Accounts and sessions.

**Revisit** If a secret must be shown again after creation (it cannot be, by design).
