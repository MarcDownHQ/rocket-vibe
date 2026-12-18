# DEC-20261218-052609 Text slash commands are written by the client

**Kind** Rule

**Status** active

**Who** unknown, implemented in 81bad7e21.

**When** 2026-10-06

**What** Commands that only decorate a message (/shrug and its kind) are applied by the apps and sent as an ordinary message, on Rocket.Chat as on Vibez; the Vibez server runs only commands that act, each through an operation it already had.

**Why** A server-side command could never write into an encrypted room.

**Where** `crates/rv-protocol/src/commands.rs#decorate`; `crates/rv-protocol/src/commands.rs#CATALOGUE`; `apps/server/src/commands.rs`. `apps/desktop/crates/rv-core/src/commands.rs` `apps/mobile/lib/commands.ts#textCommand`

**Tests** `crates/rv-protocol/src/commands.rs` unit tests; `apps/server/tests/commands.rs`. `apps/mobile/lib/commands.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Recorded in 398fe01c6.

**Revisit** If a decorating command needs server data.
