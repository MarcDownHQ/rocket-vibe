# DEC-20270101-c1ed79 Teams share zoom

**Kind** Rule

**Status** active

**Who** The maintainer requires usable Teams screen sharing in both directions. The implementing agent chose local zoom, the gestures and the limit.

**When** 2027-01-01

**What** Offer zoom from fit to 12× and panning on the expanded incoming Teams screen. Fit restores the whole picture. Keep the controls outside the image and the zoom local to the viewer.

**Why** A large desktop shown on a small display can be hard to read at fit. The existing picture viewers already have bounded panning and scaling. No change of the transmitted resolution or capture is needed.

**Where** `apps/desktop/crates/rv-gpui/src/call_full.rs`, `apps/desktop/crates/rv-gpui/src/viewer.rs`, `apps/desktop/crates/rv-gtk/src/chat_voice.rs`, `apps/desktop/crates/rv-gtk/src/rows.rs`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift`, `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/ui/imageZoom.ts`, `apps/mobile/ui/shareZoom.tsx`, `apps/mobile/ui/voice.tsx`, `apps/mobile/ui/messages.ts`.

**Tests** `apps/mobile/ui/imageZoom.test.ts`, `apps/desktop/crates/rv-gpui/src/viewer.rs`, `apps/desktop/macos/Tests/RocketVibeKitTests/ImageZoomTests.swift`.

**Evidence** A simulated slide on the Android emulator enlarged under pinch and double-tap, moved on drag, and returned to fit on request and on a presenter change. A live Teams call remains to be checked.

**Revisit** Mobile bounds use the viewport until the engine reports the picture size. Revisit when every mobile platform supplies live dimensions.
