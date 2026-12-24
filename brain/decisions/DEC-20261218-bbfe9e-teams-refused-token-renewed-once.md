# DEC-20261218-bbfe9e A refused Teams token is renewed once before the session ends

**Kind** Rule

**Status** superseded

**Who** Unknown who decided, implemented in fa26bfb1a (desktop client) and 8c2835487 (mobile client).

**When** 2026-10-21

**What** Each Teams service is called with its own credential (the chat service with the Skype token, the aggregator and the others with their bearer); a 401 renews that token once and retries, and only a refusal after the renewal ends the session. Conversation ids enter URLs as percent-encoded path segments.

**Why** Skype and bearer tokens are short-lived and kept only in memory (DEC-20261218-884aa7), so an expiry is routine and must not sign the account out.

**Where** `packages/provider-teams/src/client.ts#TeamsClient` `crates/rv-teams/src/client.rs#service_url` `crates/rv-teams/src/client.rs#call`

**Tests** `packages/provider-teams/src/provider.test.ts` `crates/rv-teams/src/client.rs`

**Evidence** Commits fa26bfb1a, 8c2835487. No legacy decision entry; rule stated in client.ts's doc comment, which mirrors `crates/rv-teams/src/client.rs`. Superseded by DEC-20261223-3719c1: another audience refused no longer ends the session.

**Revisit** If Teams tokens are persisted or Microsoft issues longer-lived chat tokens.
