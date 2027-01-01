# DEC-20270101-def6dc Teams mobile call retry

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls and a window that stays open after a failure. The implementing agent chose the retry behavior below.

**When** 2027-01-01

**What** On mobile show the call screen during placement. Keep an unsuccessful Teams call there with the reason and an explicit Call again or Join again action. An available browser link stays secondary. A callback starts a fresh attempt in the current room. Never replay a consumed invitation or dial an invitation key that has no chat.

**Why** A failed connection used to replace the native call with a browser prompt. This hid the difference between a policy refusal, a timeout and an unanswered call. A retry of a switched call must never ring the original caller.

**Where** `apps/mobile/app/call-ring/[callId].tsx`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/app/profile.tsx`, `apps/mobile/ui/callRing.tsx`, `apps/mobile/ui/messageRow.tsx`, `apps/mobile/ui/messages.ts`, `apps/mobile/ui/roomHeader.tsx`, `apps/mobile/lib/teamsCallEnd.ts`.

**Tests** `apps/mobile/lib/teamsCallEnd.test.ts`, `apps/mobile/lib/callAttempt.test.ts`, `apps/mobile/lib/teamsRings.test.ts`.

**Evidence** On an Android emulator with a local provider fixture, a 403 showed the refusal. Call again placed another attempt, a 504 showed a timeout, and Close returned to the room list. DEC-20261219-d39ffa still governs opening Teams links.

**Revisit** When Teams provides a safe callback destination for an invitation without a chat.
