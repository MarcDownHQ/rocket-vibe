# DEC-20261229-67931e Teams call progress

**Kind** Rule

**Status** active

**Who** The maintainer requires reliable one-to-one Teams pickup and outgoing calls. The implementing agent chose the acknowledgement handling, progress display and event timing.

**When** 2026-12-29

**What** Desktop and Android report ringing on the attached incoming leg while preparing an answer. For outbound one-to-one calls, play ringback on a ringing update and stop on forwarding, acceptance or hang-up. Keep an explicit voicemail indication when that destination answers. Return acceptance links inline on a direct Trouter acceptance that has no separate acknowledgement link. A failed HTTP acknowledgement can be retried on redelivery. Report 430, server errors and a reply Teams did not get (408/10056) separately from remote hang-ups; other ends follow DEC-20261231-4b3933. Use the time a conversation-end notification reached the call queue to apply the existing five-second pickup guard.

**Why** A successful dial request, an early media connection and voicemail answering all say different things about the recipient. A delayed call registration could turn a notification received at pickup into an apparent remote hang-up. Explicit call-end callbacks still apply immediately.

**Where** `crates/rv-teams/src/calling.rs`, `crates/rv-teams/src/frames.rs`, `crates/rv-teams/examples/teams-echo.rs`, `apps/desktop/crates/rv-core/src/session.rs`, `apps/desktop/crates/rv-core/src/teams_call.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-desktop/src/voice.rs`, `apps/desktop/crates/rv-gtk/src/native_call.rs`, `apps/desktop/crates/rv-gpui/src/native_call.rs`, `apps/desktop/crates/rv-ffi/src/jitsi_call.rs`, `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`, `packages/provider-api/src/calls.ts`, `packages/provider-teams/src/trouter.ts`, `packages/provider-teams/src/calling.ts`, `packages/provider-teams/src/running.ts`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/ui/messages.ts`

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`, `crates/rv-teams/src/frames.rs`, `packages/provider-teams/src/calling.test.ts`, `packages/provider-teams/src/reliability.test.ts`

**Evidence** With a 5.2 second registration delay, the Linux call test reproduced a remote hang-up from a queued event 116. The same fixture checks that a later event ends the call. Synthetic callbacks cover ringing, early media, voicemail, direct and HTTP acknowledgements, and failed delivery. See [native calls](../architecture/native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06).

**Revisit** When a paired Teams trace shows a different progress or termination sequence, or the service documents the meaning of event 116 during pickup.
