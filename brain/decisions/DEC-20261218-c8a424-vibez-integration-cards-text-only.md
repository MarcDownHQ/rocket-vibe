# DEC-20261218-c8a424 Integration cards are bounded text and navigation

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 6c85995d6).

**When** 2026-10-03

**What** A message carries at most 3 integration cards of at most 16 KiB in all, made of text and navigation links only: no executable embeds, interactive actions, authenticated URLs or remotely loaded media; cards follow the ordinary permissions, receipts, sync, search, edit and erasure of their message.

**Why** Bots and workflows post cards into every client; keeping them inert data means no client renders foreign code and none needs a per-integration trust decision.

**Where** `crates/rv-protocol/src/cards.rs#validate` `crates/rv-protocol/src/cards.rs#MAX_CARDS` `crates/rv-protocol/src/cards.rs#MAX_BYTES` `apps/server/migrations/0035_integration_cards.sql`

**Tests** `crates/rv-protocol/tests/cards.rs` `apps/server/tests/integration_cards.rs`

**Evidence** Commit 6c85995d6. docs/protocol/INTEGRATION_CARDS.md.

**Revisit** If interactive buttons (like Mattermost's) are wanted on Vibez.
