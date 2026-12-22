# DEC-20261218-40cbf1 The Vibez instance icon is public and set by administrators

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit ae7a410d9).

**When** 2026-10-09

**What** An administrator sets or removes the server's square icon (at most 2 MiB); anyone reads it without signing in, and discovery announces its revision so clients refresh it.

**Why** The apps show it on the server rail and the login screen before any session exists, like a favicon, and Rocket.Chat's own icon URL never changes, which taught the clients to rely on a revision.

**Where** `apps/server/src/instance_icon.rs#ICON_BYTES` `apps/server/src/instance_icon.rs#change` `apps/server/src/instance_icon.rs#revision` `apps/server/migrations/0054_instance_icon.sql`

**Tests** `apps/server/tests/instance_icon.rs`

**Evidence** Commit ae7a410d9. brain/architecture/rocket-chat-facts.md, Server icon (probed 2026-10-09).

**Revisit** If instances need a private icon or several sizes.
