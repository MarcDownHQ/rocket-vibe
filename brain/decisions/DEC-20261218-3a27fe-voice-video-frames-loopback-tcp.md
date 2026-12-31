# DEC-20261218-3a27fe Desktop video frames cross over loopback TCP

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in b687bd495.

**When** 2026-10-07

**What** The sidecar sends decoded video frames to rv-core over a loopback TCP stream authenticated by a random token, keeps only the latest frame per track and drops stale ones. A remote track's end marker is its last word: a picture still being converted when the track ends is refused.

**Why** Shared memory needs `unsafe`, which the desktop workspaces deny; a local stream is safe code on all three platforms, at 15 frames a second per track the copy costs little, and dropping stale frames keeps a slow window from slowing the call. Stopping a task does not stop the picture it is converting, and one sent after the end marker stayed on screen after the share was over (found by CI, 2026-12-31).

**Where** `apps/desktop/crates/rv-core/src/voice.rs#video_token` `apps/desktop/crates/rv-core/src/voice.rs#receive` `apps/desktop/voice/src/video.rs#Frames` `apps/desktop/voice/src/video.rs#Watched` `apps/desktop/voice/src/call.rs#Videos` `apps/desktop/voice/src/main.rs`

**Tests** `apps/desktop/crates/rv-core/tests/voice.rs` (video_frames_reach_the_app_and_end_with_their_track) `apps/desktop/voice/src/video.rs` (a_picture_still_converting_when_its_track_ends_is_not_shown)

**Evidence** Moved from brain/decisions.md, section 'Voice'. b687bd495 (2026-10-07), brain 35cfe4147.

**Revisit** If frame rate or resolution rises enough that the copy shows in profiles, or `unsafe` is allowed in the desktop workspaces.
