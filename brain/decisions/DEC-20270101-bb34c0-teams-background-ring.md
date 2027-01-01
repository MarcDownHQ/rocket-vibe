# DEC-20270101-bb34c0 Teams background ring

**Kind** Rule

**Status** active

**Who** The maintainer asked for reliable incoming Teams calls. The implementing agent chose to reuse the existing per-account setting and Android call notification.

**When** 2027-01-01

**What** On Android, a Teams account with background reception on rings through the existing foreground service and native incoming-call screen. Keep the offer in memory until its deadline (originally 45 seconds, now 60 under DEC-20270101-2dd914). Hand the ring to the foreground prompt on return, keeping the deadline. Accept needs the live random ring ID and the system link's nonce, or an explicit tap in the app. Check the account and room again before handing the invitation to the current provider. Decline goes to the provider that heard the ring. Transferring the same event also transfers the call record and clears the previous provider’s offer. Install the existing native Quick Crypto implementation on mobile when the runtime lacks getRandomValues, so Teams can generate endpoint IDs in either task.

**Why** A background watcher used to handle only messages. Its socket closes when the account comes to the front, so the new socket needs the original offer. Never put the offer or its action URLs in a notification. A cancelled or expired answer must not start an outgoing call.

**Where** `apps/mobile/index.ts`, `packages/provider-teams/src/index.ts#createTeamsProvider`, `apps/mobile/lib/teamsRings.ts#TeamsRings`, `apps/mobile/ui/teamsRings.ts`, `apps/mobile/ui/backgroundTask.ts#Watcher`, `apps/mobile/ui/callRing.tsx#CallRingHost`, `apps/mobile/app/call-ring/[callId].tsx#AnswerTeams`, `apps/mobile/app/call/[callId].tsx#answeredNatively`, `apps/mobile/modules/voice/index.ts`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt#VoiceModule`, `apps/mobile/ui/settingsSections.tsx#BackgroundNotifications`, `apps/mobile/ui/messages.ts`.

**Tests** `packages/provider-teams/src/callRecord.test.ts`, `apps/mobile/lib/teamsRings.test.ts`, `apps/mobile/lib/systemLinks.test.ts`.

**Evidence** Scripted Teams events cover cancellation, transfer between sockets, expiry, wrong-account actions and the opt-out. An Android debug build with simulated invitations showed the system ring, handled both buttons, dismissed a cancelled call and handed a ring to the foreground. The service and full-screen permission remain subject to Android's notification and battery settings.

**Revisit** Verify incoming calls on a physical Android device with a live Teams tenant, including after removing the app from Recents. iOS cannot keep the same watcher running.
