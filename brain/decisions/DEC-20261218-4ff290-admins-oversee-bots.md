# DEC-20261218-4ff290 Administrators oversee bots but never act as one

**Kind** Rule

**Status** active

**Who** The review of RFC 0003 decided.

**When** 2026-10-08

**What** An administrator lists every bot and its keys, revokes keys and deletes bots, but only the owner creates a key or changes scopes or the profile; each account may create at most ten bots a day.

**Why** Letting an administrator mint a key would open the private rooms and direct conversations a bot belongs to, which the server otherwise never opens to administrators; the daily cap exists because deleting a bot retires its username for good.

**Where** `apps/server/src/bots.rs#managed`; `apps/server/src/bots.rs#create_key`; `apps/server/src/bots.rs#create`; `crates/rv-protocol/src/bots.rs#BOTS_PER_DAY`.

**Tests** `apps/server/tests/bots.rs`.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Added in c819ede02.

**Revisit** If administrators need to rotate a compromised bot key on behalf of an absent owner.
