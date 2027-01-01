# DEC-20270101-1ee240 A Teams call survives a network change

**Kind** Rule

**Status** active

**Who** The maintainer wants to rely on the app instead of the web client for Teams calls (2026-12-31). The implementing agent chose the waits.

**When** 2027-01-01

**What** When a call's media is cut, both of the account's sockets prove they still work: a heartbeat goes out at once, and a socket that brings nothing within 4 s is replaced. On the desktops a change of the address this machine reaches Trouter from, looked at every 5 s, asks for the same proof. A socket lost during a call is asked for again every 5 s.

A cut connection is restarted after 5 s, 10 s through the media server, at once when it failed, then every 20 s, but only while the chat socket is up, since the answer comes through it. Once the socket is back a restart goes out at once, 3 s later if one was already waiting for its answer. One Teams refuses because another negotiation runs (491), or that crosses an offer of the other side's, goes out again like any other offer. One whose request fails goes out again after 3 s.

The call says "Reconnecting" from the cut. It is given up 70 s after the cut, and no earlier than 30 s after the socket is back. Without the socket it is given up after 120 s, which is the limit in every case. This replaces the three attempts of DEC-20261219-de9d9a.

On iPhone the media engine restarts nothing and a failed connection still ends the call. Its sockets prove themselves as on Android.

**Why** After a switch of network the old socket looked alive for up to 130 s, while the media gave up after about 70 s. Its three restarts were spent on a socket that could bring no answer.

**Where** `crates/rv-teams/src/live.rs#prove`, `crates/rv-teams/src/live.rs#home`, `apps/desktop/voice/src/recovery.rs`, `apps/desktop/voice/src/call.rs#restart`, `apps/desktop/voice/src/main.rs`, `apps/desktop/crates/rv-voice-protocol/src/lib.rs`, `apps/desktop/crates/rv-core/src/voice.rs#signalling`, `apps/desktop/crates/rv-core/src/session.rs`, `apps/desktop/crates/rv-core/src/teams/sync.rs#prove_sockets`, `apps/desktop/crates/rv-core/src/teams_call/running.rs#withdraw`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/Recovery.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/JitsiCall.kt#watch`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceEngine.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`, `apps/mobile/modules/voice/index.ts`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/lib/callLink.ts#during`, `apps/mobile/ui/sync.tsx`, `packages/provider-api/src/calls.ts`, `packages/provider-teams/src/trouter.ts#checkAlive`, `packages/provider-teams/src/running.ts#followRoute`, `packages/provider-teams/src/calls.ts`, `packages/provider-teams/src/index.ts`

**Tests** `apps/desktop/voice/src/recovery.rs`, `crates/rv-teams/src/live.rs`, `apps/desktop/crates/rv-core/tests/teams_socket.rs`, `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/tests/common/mod.rs`, `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs`, `apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/RecoveryTest.kt`, `packages/provider-teams/src/trouter.test.ts`, `packages/provider-teams/src/running.test.ts`, `packages/provider-teams/src/callRecord.test.ts`, `apps/mobile/lib/callLink.test.ts`

**Evidence** Two desktop voice engines in a private network, both heard each time. With the machine's address replaced 6 s after the cut, the restart left at 10.5 s and the media was back at 10.7 s. With the address replaced after 12 s and the signalling back after 14 s, no offer left in between, one left at 14.4 s and the media was back at 14.8 s.

An Android emulator in a call with a browser. Moved from Wi-Fi to mobile data, the other side heard it again within about 4 s, without a restart. With no network for 21 s and the signalling back 4 s after it, the screen said "Reconnecting", no offer left in between, and the sound was back 0.6 s after the signalling. With no network any more, the call ended 70 s after the cut was noticed and said the audio connection failed.

Not run against Teams, on a phone or on an iPhone.

**Revisit** If a live call shows that Teams ends it sooner than this, or that it answers a restart asked for on a new address differently.
