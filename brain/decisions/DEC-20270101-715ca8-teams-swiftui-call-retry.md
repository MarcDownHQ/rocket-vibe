# DEC-20270101-715ca8 SwiftUI keeps failed Teams calls open for retry

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls and a persistent call window. The implementing agent chose the shared desktop placement and retry logic for SwiftUI.

**When** 2027-01-01

**What** Show the native window as soon as the user starts, joins or answers a Teams call on the selected account. Cancel stops placement. Keep the reason after a failure and offer Call again or Join again when a destination exists. Open in Teams resolves the link only when requested.

**Why** Waiting for a link and then for a successful placement lost the reason when either failed. A fresh voice controller isolates retries from late events. An incoming invitation can only be used once, so retry joins its chat. A temporary ring key alone cannot be called.

**Where** `apps/desktop/crates/rv-ffi/src/jitsi_call.rs`, `apps/desktop/crates/rv-ffi/src/lib.rs`, `apps/desktop/macos/Sources/RocketVibe/CallWindow.swift`, `apps/desktop/macos/Sources/RocketVibe/Details.swift`, `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`, `apps/desktop/macos/Sources/RocketVibe/RocketVibeApp.swift`, `apps/desktop/macos/Sources/RocketVibe/RoomView.swift`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift`, `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`, `docs/protocol/rocketchat-inventory.json`, `docs/protocol/rocketchat-inventory.md`.

**Tests** `apps/desktop/crates/rv-ffi/src/jitsi_call.rs`, `apps/desktop/crates/rv-core/tests/teams_call.rs`.

**Evidence** The bridge tests exercise a failed placement, a retry in the original room and an invitation without a chat. The shared desktop tests cover refusals and cancellation. A live Teams call on macOS remains unverified.

**Revisit** When Teams supplies a callback target for invitations without a chat or the desktop placement model changes.
