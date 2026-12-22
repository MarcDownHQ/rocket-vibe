# DEC-20261218-40449b People are named as the Rocket.Chat server says

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-09

**What** The apps follow the server's public UI_Use_Real_Name setting like the official clients: off, usernames everywhere; on, real names.

**Why** In-app rows showed usernames while pushes showed real names, which read as a mix-up; the administrator decides for every client.

**Where** `apps/mobile/ui/realNames.ts#useRealNames`; `apps/mobile/lib/displayNames.ts`; `apps/desktop/crates/rv-core/src/session.rs`; `packages/provider-api/src/displayNames.ts#DisplayNameSource`.

**Tests** `apps/mobile/lib/displayNames.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Desktop fix 48c88df84 (2026-10-09).

**Revisit** If people want a personal override of the server setting.
