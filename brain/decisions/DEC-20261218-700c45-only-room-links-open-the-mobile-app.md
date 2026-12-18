# DEC-20261218-700c45 Only room links open the mobile app; a ring answers only its nonce

**Kind** Rule

**Status** active

**Who** The maintainer decided, from the 2026-11 review.

**When** 2026-11-30

**What** `redirectSystemPath` is an allow-list: room links, the iOS share extension's reopen and the kChat sign-in redirect open the app from outside, every other route is internal; a ring's answer link carries a random nonce the native ringer keeps in the app's private preferences and the route consumes once.

**Why** Any web page could fire `rocketvibe://call-ring/<id>` and have the app join a call with camera and microphone. The ring link must stay a system link because the native ringer opens the app through it; a page can fire it but cannot know the nonce.

**Where** `apps/mobile/lib/systemLinks.ts#allowedSystemPath` `apps/mobile/app/+native-intent.tsx#redirectSystemPath` `apps/mobile/app/call-ring/[callId].tsx` `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceRinging.kt` `apps/mobile/modules/notification-reply/ios/RingActions.swift` `apps/mobile/app/voice-ring/[id].tsx` `apps/mobile/lib/roomLinks.ts#systemRoomPath` `apps/mobile/lib/ringNonce.ts#consumeRingNonce`

**Tests** `apps/mobile/lib/systemLinks.test.ts` `apps/mobile/lib/roomLinks.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Only room links open the mobile app from outside; a ring answers only its own nonce (2026-11-30)'. Commits 684b92897, c2a92806c.

**Revisit** When a new deep link must open the app from outside; add it to the allow-list deliberately.
