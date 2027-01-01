# DEC-20270101-6e1975 Teams share quality

**Kind** Rule

**Status** active

**Who** The maintainer asked for legible shared screens. The implementing agent chose the capture bounds, WebRTC preference and test thresholds.

**When** 2027-01-01

**What** Fit desktop Teams shares within 1920 × 1080, and Android shares within the same bounds turned with the source. Keep smaller sources at their own size, allow a lower selected quality, and respect stricter Teams limits. Ask WebRTC to preserve resolution under pressure. Follow changes to the captured area without starting another projection.

**Why** A 1080 × 2400 display exceeds the 8160 blocks advertised in the video offer. A fixed projection size loses the shape of the screen after a turn. A receiver measuring its next interval from the last arrival can drop half the frames of a steady stream with small timing variations.

**Where** `apps/desktop/voice/src/call.rs#Videos`, `apps/desktop/voice/src/video.rs`, `apps/desktop/voice/src/main.rs`, `apps/desktop/voice/src/pcm_video.rs`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/ScreenSize.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/JitsiCall.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceEngine.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/NativeVideo.kt`.

**Tests** `apps/desktop/crates/rv-core/tests/teams_media.rs`, `apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/ScreenSizeTest.kt`.

**Evidence** Two local call engines compare sampled letter pixels against the sender preview. The mean absolute difference for ink and background separately must fall below 24 on a 0 to 255 scale within two seconds of a page change. A moving source must deliver at least 42 frames over three seconds after startup. The local run delivered 45 and took 103 to 314 ms to meet the pixel threshold across both pages and the resize. Android tests cover proportions, even dimensions, rotation and the negotiated block count.

**Revisit** Check real Teams receivers with text on scaled and wide displays, during phone rotation and after a sustained bandwidth drop. A local comparison cannot measure the remote client's scaling or the legibility of its fonts.
