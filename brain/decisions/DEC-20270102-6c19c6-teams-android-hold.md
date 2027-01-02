# DEC-20270102-6c19c6 Hold and resume in Android Teams calls

**Kind** Rule

**Status** active

**Who** Implementer choice for the Android call screen using DEC-20270102-8e3fd0 and DEC-20270102-d93534, following the desktop controls in DEC-20270102-31ee8e.

**When** 2027-01-02

**What** Connect the Teams Hold controller on Android only when the voice module offers setCallHeld. Scope its commands, acknowledgements and displayed state to the current call. Show Hold on eligible connected pairs. Show Resume while the request is pending or accepted, with elapsed time from acceptance. Preserve mute and leave controls during local silence. On a refused Hold allow Back and, where possible, Retry. A failed Resume offers Retry. Require Back to return after replacement. Explain a stopped share independently of the server reply.

**Why** A previous screen or an earlier leg can still have outstanding events when another call owns the engine. A stale command or a failed media change cannot be allowed to restore sound. Ending a share happens locally even if Teams refuses Hold.

**Where** `apps/mobile/app/call/[callId].tsx`, `apps/mobile/lib/teamsHold.ts`, `apps/mobile/ui/messages.ts`, `apps/mobile/lib/callShare.ts`, `apps/mobile/ui/voice.tsx`. The generated inventories are `docs/protocol/rocketchat-inventory.json` and `docs/protocol/rocketchat-inventory.md`.

**Tests** `apps/mobile/lib/teamsHold.test.ts`.

**Evidence** Unit tests cover capability checks, elapsed time, actions after failures, stale presses and the share notice. An Android emulator exercised the call screen against simulated Teams replies and media acknowledgements.

**Revisit** Verify with two Teams accounts on a current native build. The iOS voice module still lacks local hold.
