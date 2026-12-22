# DEC-20261222-5c1d9e iOS shares the screen through a broadcast extension

**Kind** Rule

**Status** active

**Who** The maintainer asked to close the iOS gaps of the parity page. The design is an agent default.

**When** 2026-12-22

**What** Screen sharing on iOS uses a ReplayKit broadcast upload extension. It sends JPEG frames and 48 kHz mono sound to the app through a Unix socket in the app group, and the app publishes them in the call it already holds. The shared sound joins the microphone track. In-app capture stays only as the simulator's fallback.

**Why** In-app capture stops at the app's own window. The extension runs in its own process with about 50 MB of memory, so it cannot hold a WebRTC connection of its own beside the frames, and a second connection would show a second participant. One track for voice and shared sound is what Android already does.

**Where** `apps/mobile/plugins/with-ios-screen-broadcast.js`; `apps/mobile/plugins/ios-app-extension.js`; `apps/mobile/plugins/with-ios-push.js`; `apps/mobile/plugins/ios-screen-broadcast/**`; `apps/mobile/modules/voice/**`; `apps/mobile/app.json`; `apps/mobile/scripts/ios-screen-check.swift`; `apps/mobile/scripts/ios-simulator-build.sh`; `.github/workflows/mobile-ios.yml`.

**Tests** `apps/mobile/plugins/with-ios-screen-broadcast.test.mjs`; `apps/mobile/scripts/ios-screen-check.swift` runs the frame transport and the sound buffer.

**Evidence** The transport check passes on Linux and in the iOS workflow. Sharing from a signed iPhone has not been tried yet.

**Revisit** After the first run on a device: the sound of the call itself in the shared sound, and the frame size.
