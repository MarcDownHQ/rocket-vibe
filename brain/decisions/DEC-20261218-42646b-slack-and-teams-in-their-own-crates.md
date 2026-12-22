# DEC-20261218-42646b Slack and Teams wire code lives in crates of their own

**Kind** ADR

**Status** active

**Who** The maintainer decided one crate per provider (2026-10-23). The implementing agent drew the line at the wire.

**When** 2026-10-24

**What** The code that speaks to Slack and Teams lives in `crates/rv-slack` and `crates/rv-teams`, on `crates/rv-provider` for what they share with rv-core (REST client and dialects, live socket frames, normalized types, presence, emoji, TLS): sign-in, requests, the live connection, translation and paging go down (each crate's `service`); what writes the store, the outbox and the sessions stays in rv-core. Each crate is its own workspace and lock, and rv-core re-exports the moved modules under their old paths and hands the app version down through `rv_core::identify()`.

**Why** Per-provider crates build and test alone and know nothing of rv-core's other account kinds; re-exports kept the GTK and Swift apps unchanged. A library cannot read the app's version, so the user agent receives it at start.

**Where** `crates/rv-slack/Cargo.toml` `crates/rv-slack/Cargo.lock` `crates/rv-slack/rustfmt.toml` `crates/rv-slack/src/service.rs` `crates/rv-teams/Cargo.toml` `crates/rv-teams/Cargo.lock` `crates/rv-teams/rustfmt.toml` `crates/rv-teams/src/service.rs` `crates/rv-provider/Cargo.toml` `crates/rv-provider/Cargo.lock` `crates/rv-provider/rustfmt.toml` `apps/desktop/crates/rv-core/src/lib.rs#identify` `apps/desktop/crates/rv-core/src/slack/mod.rs` `apps/desktop/crates/rv-core/src/slack/sync.rs` `apps/desktop/crates/rv-core/src/teams/mod.rs` `apps/desktop/crates/rv-core/src/teams/actions.rs` `crates/rv-provider/src/lib.rs` `crates/rv-provider/src/socket.rs`

**Tests** `.github/workflows/providers.yml` `apps/desktop/crates/rv-core/tests/teams.rs` `apps/desktop/crates/rv-core/tests/slack.rs`

**Evidence** Moved from brain/decisions.md, section 'Slack and Teams leave rv-core for crates of their own (2026-10-24)'. Commits 4988d65b3 (rv-provider), 0213569a9 (rv-slack).

**Revisit** If a provider crate needs to write the store itself, or the per-crate locks drift apart.

**Alternatives** Keep Slack and Teams as modules inside rv-core; one shared providers crate.

**Consequences** Each crate keeps its own `Cargo.lock` to update; rv-core converts each crate's `Session` into its `SessionInfo`.
