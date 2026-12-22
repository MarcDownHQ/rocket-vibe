# DEC-20261218-5b36ef An imported account joins a Vibez account of the same name

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent with the import (2026-11-02).

**When** 2026-11-02

**What** When a Vibez account already has the username a Rocket.Chat account maps to, and no earlier pass mapped it, the import maps the Rocket.Chat person onto it instead of creating `<name>_rc`; the Vibez account keeps its password and the report counts it (`users_joined_to_existing_accounts`). When the names differ, the operator names the pair with `--join <rocketchat>=<vibez>` (added 2026-12-22), and a homonym of that account gets `_rc` instead.

**Why** An operator typically creates their own Vibez account first; splitting their Rocket.Chat history from it would be the surprise.

**Where** `apps/server/src/rocketchat_import/users.rs` `apps/server/src/rocketchat_import/mod.rs#join_target` `apps/server/src/main.rs#joined_accounts`

**Tests** `apps/server/src/rocketchat_import/tests.rs` `apps/server/scripts/check.sh`

**Evidence** Moved from brain/decisions.md, section 'An imported account joins a Vibez account of the same name (2026-11-02)'. Commit 36e5bd393.

**Revisit** If an import onto a shared instance must keep same-named strangers apart.
