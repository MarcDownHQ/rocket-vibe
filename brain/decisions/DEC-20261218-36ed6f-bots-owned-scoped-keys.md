# DEC-20261218-36ed6f Bots are owned accounts acting with scoped API keys

**Kind** ADR

**Status** active

**Who** The maintainer decided (RFC 0003).

**When** 2026-10-08

**What** A Vibez bot is an account owned by a person, acting through API keys that are sessions of their own device; a route gate admits a key only on the routes of its scopes (deny by default), a bot can never do what its owner could not (no administration, account security or room creation), cannot sign in, and is flagged on every user the server describes; anyone may create bots when the instance setting `user_bots` allows it, administrators always.

**Why** Reusing the session model makes every existing check (membership, room rights, read proofs, revocation) apply unchanged, deny by default keeps new routes closed to bots, and the flag stops a bot named `admin` from passing as a person.

**Where** `apps/server/src/bots.rs#gate`; `apps/server/src/bots.rs#route_scope`; `apps/server/src/bots.rs#reference`; `apps/server/migrations/0052_bots.sql`; `crates/rv-protocol/src/bots.rs`; `apps/mobile/ui/bots.tsx`; `apps/web/src/bots.ts`; `apps/desktop/crates/rv-core/src/native/bots.rs`. `apps/desktop/crates/rv-ffi/src/native_bots.rs` `apps/desktop/crates/rv-gtk/src/settings/native_bots.rs`; `apps/mobile/ui/botBadge.tsx`; `apps/mobile/ui/botsModel.ts`; `apps/desktop/macos/Sources/RocketVibe/BotsSection.swift`; `apps/desktop/macos/Sources/RocketVibeKit/BotsModel.swift`

**Tests** `apps/server/tests/bots.rs`; `apps/server/src/bots.rs` unit tests (the_reference_is_the_gate_table); `apps/desktop/crates/rv-core/tests/native_bots.rs`; `apps/mobile/providers/vibez/botsTransport.test.ts`; `apps/mobile/ui/botsModel.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. RFC 0003 (docs/rfcs), recorded in 4e321b573; contract in docs/protocol/BOTS.md.

**Revisit** When a workflow or integration needs a scope no route table entry expresses.

**Alternatives** A separate bot identity with its own permission checks; unscoped tokens equal to the owner's session.

**Consequences** Every new route must be listed in the gate's table to reach bots; the API reference the apps show is served from that table so it cannot drift; workflows are built on bots.
