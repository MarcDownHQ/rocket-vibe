# DEC-20270102-d93534 Local hold in the Android Teams media engine

**Kind** Rule

**Status** active

**Who** Implementer choice for the Android counterpart of DEC-20270102-8bd4e3.

**When** 2027-01-02

**What** Scope local hold to the current externally signalled call. Detach the microphone, suspend recording and playback, close the camera and end sharing. Cancel any outstanding screen consent or projection startup. Keep normal directions on replacement connections. Resume uses the current mute and deafen settings and starts a fresh camera if one was active. Screen sharing always needs a new request.

**Why** Changing only the user mute setting would lose the user's preference and leave video running. MediaProjection consent and foreground service startup can both complete after a hold and resume. Each result must still belong to an active request.

**Where** `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/JitsiCall.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceEngine.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`, `apps/mobile/modules/voice/index.ts`, `apps/mobile/lib/holdMusic.ts`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/ProjectionRequest.kt`.

**Tests** `apps/mobile/modules/voice/android/build.gradle`, `apps/mobile/modules/voice/android/src/androidTest/java/com/rocketvibe/voice/LocalHoldTest.kt`, `apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/ProjectionRequestTest.kt`, `apps/mobile/lib/holdMusic.test.ts`.

**Evidence** Local WebRTC offers and answers on the Android emulator retain send and receive directions during hold. Unit tests cover late projection callbacks and suppression of the music loop.

**Revisit** Exercise the full sequence with a live Teams peer once the hold requests and controls are wired up.
