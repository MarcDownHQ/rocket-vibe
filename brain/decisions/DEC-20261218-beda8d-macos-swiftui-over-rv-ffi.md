# DEC-20261218-beda8d A SwiftUI macOS app over rv-ffi

**Kind** ADR

**Status** active

**Who** The maintainer.

**When** 2026-09-29

**What** macOS gets a SwiftUI app over rv-ffi (UniFFI proc-macros) that runs its own tokio runtime, shares accounts, keychain items and databases with the GTK install, receives parsed records so Swift never parses server documents, and records voice as AAC m4a; the GTK build on macOS keeps drawing with cairo.

**Why** GTK on macOS had to draw with cairo because the GL renderer drew emoji as ? and crawled without a GPU, which made it feel laggy; AVFoundation cannot write Ogg/Opus.

**Where** `apps/desktop/crates/rv-ffi/src/lib.rs`; `apps/desktop/crates/rv-gtk/src/macos.rs#bundle_environment`; `apps/desktop/macos/Sources/RocketVibe/RocketVibeApp.swift`. `apps/desktop/crates/rv-ffi/Cargo.toml` `apps/desktop/crates/rv-ffi/src/bin/uniffi-bindgen-swift.rs` `apps/desktop/crates/rv-ffi/src/model.rs` `apps/desktop/crates/rv-ffi/src/markup.rs` `apps/desktop/crates/rv-ffi/src/accounts.rs` `apps/desktop/crates/rv-ffi/src/people.rs` `apps/desktop/crates/rv-ffi/src/writing.rs`; `apps/desktop/macos/Sources/RocketVibeKit/Relay.swift`

**Tests** `.github/workflows/desktop-swiftui.yml`; `apps/desktop/crates/rv-gtk/src/tests/windows_cairo.rs`. `apps/desktop/crates/rv-ffi/tests/live.rs` `apps/desktop/crates/rv-ffi/tests/rendering_corpus.rs`

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Plan 404c43066 (2026-09-29), rv-ffi 8ba20cdcb; cairo setting 434e36360 (2026-09-25). Built and notarized on CI, not yet walked against a server on a Mac at the time of the legacy entry.

**Revisit** If GTK's GL renderer works on macOS without a GPU.

**Alternatives** Keep GTK as the only macOS front end.

**Consequences** Two desktop front ends must stay at parity; SwiftUI views compile only on macOS CI.
