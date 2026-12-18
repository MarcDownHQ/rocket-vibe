# DEC-20261218-5b36ef An imported account joins a Vibez account of the same name

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent with the import (2026-11-02).

**When** 2026-11-02

**What** When a Vibez account already has the username a Rocket.Chat account maps to, and no earlier pass mapped it, the import maps the Rocket.Chat person onto it instead of creating `<name>_rc`; the Vibez account keeps its password and the report counts it (`users_joined_to_existing_accounts`).

**Why** An operator typically creates their own Vibez account first; splitting their Rocket.Chat history from it would be the surprise.

**Where** `apps/server/src/rocketchat_import/users.rs`

**Tests** `apps/server/scripts/check.sh`

**Evidence** Moved from brain/decisions.md, section 'An imported account joins a Vibez account of the same name (2026-11-02)'. Commit 36e5bd393. No dedicated test; the server gate only compiles and lints it.

**Revisit** If an import onto a shared instance must keep same-named strangers apart.
