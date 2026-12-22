# DEC-20261218-278491 Optimistic session resume

**Kind** Rule

**Status** active

**Who** unknown, implemented in 0b04e3005.

**When** 2026-07-10

**What** The stored session is trusted at start and validated in the background; an unreachable server never drops it.

**Why** Starting offline or on a flaky network must show the account's data immediately, and a network error says nothing about the token.

**Where** `apps/mobile/lib/auth.ts#resumeSession`; `apps/mobile/ui/session.tsx`.

**Tests** `apps/mobile/lib/auth.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Implemented in 0b04e3005 (2026-07-10).

**Revisit** If a server requires revalidation before any data is shown.
