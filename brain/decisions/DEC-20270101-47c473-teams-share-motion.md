# DEC-20270101-47c473 Receive Teams screen motion at up to 30 fps

**Kind** Rule

**Status** active

**Who** The maintainer asked for reliable screen sharing in both directions. The implementing agent chose the receive ceiling and the timing thresholds.

**When** 2027-01-01

**What** Allow up to 30 fps for incoming Teams shares. Request up to 8160 blocks per frame and 244800 per second for meeting screens on desktop and mobile. Keep the existing capture choices, 15 fps default and stricter server limits. Only remote Teams screens need the faster desktop display interval.

**Why** Selecting 30 fps at the sender still delivered only 45 frames in three seconds at the receiver. Meeting subscriptions separately limited incoming shares to 15 fps. GTK and SwiftUI checked for frames only 25 times per second.

**Where** `crates/rv-teams/src/datachannel.rs`, `packages/provider-teams/src/datachannel.ts`, `apps/desktop/voice/src/video.rs`, `apps/desktop/voice/src/call.rs`, `apps/desktop/voice/src/main.rs`, `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-gtk/src/chat_voice.rs`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift`.

**Tests** `crates/rv-teams/src/datachannel.rs` and `packages/provider-teams/src/datachannel.test.ts` check the meeting request. `apps/desktop/crates/rv-core/tests/teams_media.rs` measures motion at 720p before and after a 15 fps limit. It also checks the existing 1080p default.

**Evidence** Two local call engines delivered 90 frames in three seconds at 30 fps and 45 under the lower limit. The test samples the receiving controller. It does not measure display refresh on a physical device or a live Teams meeting.

**Revisit** If meeting traces show a different negotiated ceiling or mobile measurements show excess data or power use.
