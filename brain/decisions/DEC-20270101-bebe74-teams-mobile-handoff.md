# DEC-20270101-bebe74 Teams mobile handoff

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls. The implementing agent chose to reuse the current mobile call screen and the invitation’s original provider.

**When** 2027-01-01

**What** Keep the first call running until the second attaches. Tie the End and answer action to the original engine room and check it again on the native queue. Decline or a missed call leaves the first connection untouched.

**Why** Opening a second call screen let error cleanup disconnect the shared engine after a refusal. A group join could also open the microphone before attachment.

**Where** `apps/mobile/app/call/[callId].tsx`, `apps/mobile/lib/call.ts`, `apps/mobile/lib/callAttempt.ts`, `apps/mobile/lib/teamsRings.ts`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceRinging.kt`, `apps/mobile/modules/voice/android/src/main/res/values-fr/strings.xml`, `apps/mobile/modules/voice/android/src/main/res/values/strings.xml`, `apps/mobile/modules/voice/index.ts`, `apps/mobile/modules/voice/ios/VoiceEngine.swift`, `apps/mobile/ui/callRing.tsx`, `apps/mobile/ui/messages.ts`, `apps/mobile/ui/teamsRings.ts`, `apps/mobile/ui/voice.tsx`.

**Tests** `apps/mobile/lib/teamsRings.test.ts`, `apps/mobile/lib/callAttempt.test.ts` and `apps/mobile/lib/call.test.ts`.

**Evidence** The provider validates attachment and the remote offer before it calls the engine. Android closes the old Jitsi session synchronously. iOS disconnects the old peer before creating its replacement.

**Revisit** Verify two live calls on Android and iOS, including an invitation on a second account.
