# DEC-20261229-977a77 Restarting video after a Teams screen share changes hands

**Kind** Rule

**Status** active

**Who** The maintainer requires validation of camera and screen feeds. The implementing agent chose the recovery on sender refusal.

**When** 2026-12-29

**What** In a direct call that renegotiates video, try the existing sender first. If it refuses the new track, attach it as for a first capture and renegotiate. Preserve calls with fixed video sections.

**Why** The other participant's screen can take a new section and retire the first sender. On the first participant's next share WebRTC refused the track. The desktop engine never sent an offer.

**Where** `apps/desktop/voice/src/call.rs#Videos::attach`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/JitsiCall.kt#attachVideo`

**Tests** `apps/desktop/crates/rv-core/tests/teams_media.rs#teams_audio_camera_and_screen_in_both_directions`

**Evidence** Two local Linux voice engines exchanged camera and screen patterns. The original engine timed out waiting for a new offer after sharing changed hands twice. The rebuilt engine replaced the refused sender, and the other participant decoded the moving screen again.

**Revisit** If direct calls begin reserving permanent video sections or the WebRTC binding changes how it reports a stopped sender.
