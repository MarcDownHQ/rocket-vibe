# DEC-20261223-3719c1 Only the sign-in refused ends a Teams session

**Kind** Rule

**Status** active

**Supersedes** DEC-20261218-bbfe9e

**Who** The maintainer asked for every finding of the Teams audit to be fixed (2026-12-23); an agent chose the rules below.

**When** 2026-12-23

**What** Each Teams service is called with its own credential (the chat service with the Skype token, the others with a bearer per audience). A 401 renews that credential once and retries. A second refusal ends the session only when it concerns the sign-in itself: Microsoft refuses the refresh token for the Spaces audience, or `authz` answers 401 to a bearer just renewed. Any other audience refused fails its own call and leaves the account signed in. A read, a `PUT` or a `DELETE` answered 429, or 503 with `Retry-After`, waits it out, three tries of at most five seconds each; a `POST` is never repeated that way. Conversation ids enter URLs as percent-encoded path segments.

**Why** A tenant can refuse one service (Graph, Substrate, presence) by policy while chat works, and the old rule signed the whole account out for it. The tokens live in memory only (DEC-20261218-884aa7), so an expiry is routine. A `POST` that was throttled may still have been taken, so only the outbox, which looks for the message first, sends it again.

**Where** `crates/rv-teams/src/auth.rs` `crates/rv-teams/src/client.rs#service_url` `crates/rv-teams/src/client.rs#call` `packages/provider-teams/src/auth.ts` `packages/provider-teams/src/client.ts#TeamsClient`

**Tests** `crates/rv-teams/src/client.rs` `apps/desktop/crates/rv-core/tests/teams_reliability.rs` `packages/provider-teams/src/reliability.test.ts` `packages/provider-teams/src/provider.test.ts`

**Evidence** Findings of a comparison with other Teams clients, re-read in our code; replayed against fake servers, not against a live tenant. The claims challenge of continuous access evaluation is not handled: no tenant that uses it was available.

**Revisit** If a tenant with continuous access evaluation is available, or Teams tokens are persisted.
