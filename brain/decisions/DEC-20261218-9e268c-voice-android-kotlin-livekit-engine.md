# DEC-20261218-9e268c Android voice is a Kotlin module over the LiveKit SDK

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in 66c304d8c.

**When** 2026-10-07

**What** Android voice runs in a Kotlin Expo module over the LiveKit Android SDK, with JS driving it through `apps/mobile/lib/voice.ts`, not through `react-native-webrtc`.

**Why** react-native-webrtc is a fragile bet under the New Architecture on RN 0.86 (the reason the Jitsi SDK was refused too), and audio needs no JS-side media.

**Where** `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceEngine.kt#VoiceEngine` `apps/mobile/modules/voice/android/build.gradle` `apps/mobile/modules/voice/index.ts` `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt` `apps/mobile/lib/voice.ts#VoiceController` `apps/mobile/app/voice/[rid].tsx` `apps/mobile/app/voice/menu.tsx` `apps/mobile/app/voice/person.tsx` `apps/mobile/ui/voice.tsx` `apps/mobile/ui/slider.tsx`

**Tests** `apps/mobile/lib/voice.test.ts` drives the controller over a fake engine; `apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/MicrophoneTest.kt`; `.github/workflows/mobile.yml` builds the module

**Evidence** Moved from brain/decisions.md, section 'Voice'. Module added in 66c304d8c (2026-10-07).

**Revisit** If react-native-webrtc becomes stable under the New Architecture and JS-side media is needed.
