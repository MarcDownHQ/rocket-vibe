# DEC-20261218-f79b06 Rocket.Chat import reads MongoDB, keeps passwords and ciphertext

**Kind** ADR

**Status** active

**Who** The maintainer decided all three points (2026-11-02).

**When** 2026-11-02

**What** The Rocket.Chat import reads the Rocket.Chat MongoDB (live or a restored dump), not its REST API; it keeps passwords by storing Rocket.Chat's bcrypt as `rc-bcrypt:<hash>` and replacing it with Argon2 at first sign-in; encrypted rooms come over as ciphertext under a placeholder, with each member's wrapped room key and each person's wrapped private key, for later decryption in the apps.

**Why** REST hides password hashes, reaches private rooms and DMs only where the admin is a member, pages slowly under rate limits and serves files one by one; the database has everything at once. Keeping passwords spares every user a reset; keeping ciphertext lets a later decryption rewrite messages without a second import instead of dropping them.

**Where** `apps/server/src/rocketchat_import/source.rs` `apps/server/src/rocketchat_import/mod.rs` `apps/server/src/rocketchat_import/messages.rs#ENCRYPTED_PLACEHOLDER` `apps/server/src/rocketchat_import/assets.rs` `apps/server/src/rocketchat_import/text.rs` `apps/server/src/auth.rs#ROCKETCHAT_BCRYPT` `apps/server/migrations/0065_rocketchat_import.sql`

**Tests** `apps/server/src/auth.rs` `apps/server/src/rocketchat_import/text.rs` `apps/server/scripts/check.sh`

**Evidence** Moved from brain/decisions.md, section 'The Rocket.Chat import reads MongoDB, keeps passwords and keeps ciphertext (2026-11-02)'. Commit d88a4d879. Only `auth.rs` (rc-bcrypt refusal) and `text.rs` have unit tests; no automated test runs an import end to end.

**Revisit** When Rocket.Chat changes its MongoDB collections (a major version past 8.5) or ships an export format.

**Alternatives** Import over REST; reset every password; drop encrypted messages.

**Consequences** The import depends on Rocket.Chat's internal collections as read on 8.5.1. Old bcrypt hashes persist until each user signs in once.
