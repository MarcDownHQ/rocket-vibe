# DEC-20261218-9d69c6 SwiftUI voice reuses the rv-voice sidecar

**Kind** Rule

**Status** active

**Who** Not recorded; LiveKit's Swift SDK was the first plan, replaced in 5566797fa.

**When** 2026-10-07

**What** The SwiftUI app drives the same `rv-voice` sidecar through rv-ffi, which exports rv-core's VoiceController with a supervisor task doing what GTK's UI loop does (hang up a declined ring, end a direct call left alone); Swift only draws.

**Why** The listening features (per-person volume, local mute, input volume and level, RNNoise, the voice gate, devices by id) live in the sidecar's audio path; the Swift SDK would have meant writing them a third time and keeping two desktop engines in step.

**Where** `apps/desktop/crates/rv-ffi/src/native_voice.rs#VoiceController` `apps/desktop/macos/Sources/RocketVibeKit/VoiceModel.swift` `apps/desktop/macos/Sources/RocketVibe/Voice.swift`

**Tests** `.github/workflows/desktop-swiftui.yml` builds the SwiftUI app with the sidecar; no dedicated test of the supervisor exists

**Evidence** Moved from brain/decisions.md, section 'Voice'. rv-ffi voice added in 5566797fa (2026-10-07); brain page 14d5c5340.

**Revisit** If the sidecar's audio path moves into rv-core or LiveKit's Swift SDK gains the listening controls.
