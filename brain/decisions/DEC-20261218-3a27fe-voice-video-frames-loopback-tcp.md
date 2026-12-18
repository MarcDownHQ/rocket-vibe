# DEC-20261218-3a27fe Desktop video frames cross over loopback TCP

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in b687bd495.

**When** 2026-10-07

**What** The sidecar sends decoded video frames to rv-core over a loopback TCP stream authenticated by a random token, keeps only the latest frame per track and drops stale ones.

**Why** Shared memory needs `unsafe`, which the desktop workspaces deny; a local stream is safe code on all three platforms, at 15 frames a second per track the copy costs little, and dropping stale frames keeps a slow window from slowing the call.

**Where** `apps/desktop/crates/rv-core/src/voice.rs#video_token` `apps/desktop/crates/rv-core/src/voice.rs#receive` `apps/desktop/voice/src/video.rs#Frames`

**Tests** `apps/desktop/crates/rv-core/tests/voice.rs` (video_frames_reach_the_app_and_end_with_their_track)

**Evidence** Moved from brain/decisions.md, section 'Voice'. b687bd495 (2026-10-07), brain 35cfe4147.

**Revisit** If frame rate or resolution rises enough that the copy shows in profiles, or `unsafe` is allowed in the desktop workspaces.
