# DEC-20270102-3e68ba Transfer a Teams call from Android

**Kind** Rule

**Status** active

**Who** Implementer choice for the Android controls using DEC-20270102-12ec3e and DEC-20270102-6c19c6.

**When** 2027-01-02

**What** Offer Transfer on a connected pair with native hold support, the required Teams links and directory search for the call’s account. Open the picker on hold. Filter to a different work account. Confirm the two names and warn about voicemail. Keep End available, leave cancellation and failure on hold, and retain the transfer result until Close.

**Why** Picking a colleague must not send a request. Disambiguating work accounts before confirmation reduces wrong transfers. A callback from an earlier leg or screen must not send a new transfer. Acceptance precedes the final outcome.

**Where** `apps/mobile/app/call/[callId].tsx`, `apps/mobile/lib/teamsTransfer.ts`, `apps/mobile/lib/teamsHold.ts`, `apps/mobile/ui/teamsTransfer.tsx`, `apps/mobile/ui/messages.ts`, `docs/protocol/rocketchat-inventory.json`, `docs/protocol/rocketchat-inventory.md`.

**Tests** `apps/mobile/lib/teamsTransfer.test.ts`.

**Evidence** Unit tests cover eligible accounts, stale controls, confirmation, duplicate presses and outcomes. An Android emulator exercised cancellation, search, confirmation, failure and retry to completion with simulated media and Teams replies.

**Revisit** Verify against live Teams with three test accounts, including forwarding to voicemail and retry after failure.
