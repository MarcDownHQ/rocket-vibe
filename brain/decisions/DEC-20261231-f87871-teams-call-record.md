# DEC-20261231-f87871 Teams call record

**Kind** Rule

**Status** active

**Who** The maintainer requires Teams calls that can be relied on in place of Teams' web client. The implementing agent chose what a record holds, the limits and the words.

**When** 2026-12-31

**What** Each native Teams call, placed or ringing, leaves a text record on the device: every step and its result, socket losses and returns, address changes, candidate counts by type, the media path's types, a media sample every ten seconds, each share, and who ended the call with Teams' codes. The last 50 calls are kept, and "Copy call report" in Settings > Voice copies them. A line only takes the recorder's own words and numbers: names, accounts, phone numbers, chats, addresses, links, keys, SDP and Teams' phrases never enter one, and an unknown word reads "unlisted". Nothing is sent by the app. A record that cannot be written never touches the call.

**Why** A call that went wrong left scattered log lines, or nothing on Android, so its cause could not be told afterwards. A report people are asked to send must be safe to send unread.

**Where** `apps/desktop/crates/rv-core/src/call_record.rs`, `packages/provider-api/src/callRecord.ts`, `apps/desktop/crates/rv-core/src/voice.rs#record_next`, `apps/desktop/crates/rv-core/src/session.rs#Ringing`, `apps/desktop/crates/rv-core/src/teams_call.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/src/teams/sync.rs`, `apps/desktop/crates/rv-core/src/lib.rs`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/Cargo.toml`, `apps/desktop/crates/rv-voice-protocol/src/lib.rs`, `apps/desktop/voice/src/call.rs`, `crates/rv-teams/src/service.rs`, `apps/desktop/crates/rv-ffi/src/lib.rs`, `apps/desktop/crates/rv-gpui/src/settings/voice.rs`, `apps/desktop/crates/rv-gtk/src/settings/voice.rs`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift`, `packages/provider-api/src/calls.ts`, `packages/provider-teams/src/calls.ts`, `packages/provider-teams/src/index.ts`, `packages/provider-teams/src/running.ts`, `packages/provider-teams/src/trouter.ts`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/index.ts`, `apps/mobile/lib/callRing.ts`, `apps/mobile/lib/call.ts`, `apps/mobile/modules/voice/index.ts`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/MediaNews.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/JitsiCall.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceEngine.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`, `apps/mobile/ui/callRecords.ts`, `apps/mobile/ui/messages.ts`, `apps/mobile/ui/settingsSections.tsx`

**Tests** `apps/desktop/tests/ui/check_settings.py`, `apps/mobile/lib/call.test.ts`, `apps/desktop/crates/rv-core/src/call_record.rs`, `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/tests/teams_media.rs`, `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs`, `apps/desktop/voice/src/call.rs`, `packages/provider-api/src/callRecord.test.ts`, `packages/provider-teams/src/callRecord.test.ts`, `apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/MediaNewsTest.kt`

**Evidence** The desktop record is asserted on the real media engine by the two-way media check, both ways of a share included. The rest runs against scripted calls. No record of a live Teams call has been read yet. See [native calls](../architecture/native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06).

**Revisit** When a report cannot explain a call that went wrong, or when another provider's calls need one.
