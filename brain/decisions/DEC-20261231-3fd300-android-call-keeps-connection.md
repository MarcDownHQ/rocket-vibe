# DEC-20261231-3fd300 Android call keeps connection

**Kind** Rule

**Status** active

**Who** The maintainer asked for Teams calls that can be relied on and for screen sharing that works both ways. The implementing agent chose how the connection is held, the banner and what the stage shows first.

**When** 2026-12-31

**What** On mobile, an account that signals calls over its own socket (Teams, WhatsApp) keeps that socket, reconnection included, from the opening of the call screen until the voice engine no longer has the call, whatever is in front of the app. On Android a headless task keeps JavaScript's timers running for as long. With no call, going behind closes the socket as before. While the screen is shared, the call and its notification say so, each with "Stop sharing". Someone else's shared screen takes the stage before one's own. The app turns with the phone only while a shared screen fills it.

**Why** The app closed its socket whenever it left the front, which the microphone and screen share dialogs, a locked phone and the shared app all cause. The other side's answer, hang-up or share was then lost, and a share started from another app never got through. The push that covers messages carries none of that. The voice service already runs in the foreground during a call, so the socket costs no extra notification.

**Where** `apps/mobile/lib/callLink.ts`, `apps/mobile/lib/callStage.ts`, `apps/mobile/lib/call.ts`, `apps/mobile/ui/callTimers.ts`, `apps/mobile/ui/sync.tsx`, `apps/mobile/ui/voice.tsx`, `apps/mobile/ui/messages.ts`, `apps/mobile/index.ts`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/app/voice/[rid].tsx`, `apps/mobile/modules/voice/index.ts`, `apps/mobile/modules/voice/android/build.gradle`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceService.kt`, `apps/mobile/modules/voice/android/src/main/res/values/strings.xml`, `apps/mobile/modules/voice/android/src/main/res/values-fr/strings.xml`

**Tests** `apps/mobile/lib/callLink.test.ts`, `apps/mobile/lib/callStage.test.ts`, `apps/mobile/lib/call.test.ts`

**Evidence** On an Android 16 emulator, in a WebRTC call with a browser, on an account with a live socket: the connection stayed open through both dialogs, 18 s behind another app while sharing, and 40 s locked (a timer due every second never came more than 1.1 s apart). A hang-up from the other side ended the locked call and closed the connection at once. Not run: a live Teams or WhatsApp call, a real phone, iOS. See [native calls](../architecture/native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06).

**Revisit** When a real phone in Doze drops the connection during a call, or when Android restricts headless tasks started during a call.
