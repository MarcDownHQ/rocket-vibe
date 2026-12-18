# DEC-20261218-54b36e Vibez schema changes only through appended numbered migrations

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent with the server bootstrap (commit 7a3fa5b4d).

**When** 2026-09-30

**What** The Vibez PostgreSQL schema evolves only through numbered files in `apps/server/migrations/`, applied by `sqlx::migrate!` when any subcommand opens the database; a file is never edited once it has shipped, and a removal (the retired meetings, 0050) is a new migration that drops the tables.

**Why** sqlx records a checksum per applied migration and refuses a changed one, and every operator command migrates, so the numbered sequence is the only path that upgrades every instance the same way and leaves an audit trail of the schema.

**Where** `apps/server/migrations/*.sql` `apps/server/src/lib.rs#from_pool_with_auth_key`

**Tests** `apps/server/tests/server.rs` (every sqlx test starts from an empty database and runs all migrations) `apps/server/scripts/check.sh`

**Evidence** Commit 7a3fa5b4d (0001_initial.sql); 5d5862535 (0050_drop_meetings.sql drops the retired meeting tables rather than deleting 0037). Git history shows only 0049, 0051, 0052 and 0053 edited after creation, all on unreleased feature branches before landing. brain/architecture/server.md, section Process.

**Revisit** If a migration ever needs to be rewritten in place (a squashed baseline for new instances), or the server moves off sqlx.
