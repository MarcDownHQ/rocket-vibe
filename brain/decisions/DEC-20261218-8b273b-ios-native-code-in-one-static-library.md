# DEC-20261218-8b273b iOS native Rust code ships in one static library

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 3f7cc8ed5.

**When** 2026-12-13

**What** The rv-ios crate links crypto, WhatsApp, voice, ZIP and Opus into one static library built by scripts/ios-native.sh (prepare before pod install, build for Xcode's SDK), with its own lock file.

**Why** One archive keeps the Rust runtime and shared transitive dependencies unique; several static libraries would duplicate symbols in the app.

**Where** `apps/mobile/native-ios/Cargo.toml` `apps/mobile/native-ios/Cargo.lock` `apps/mobile/native-ios/src/lib.rs` `apps/mobile/native-ios/src/voice.rs` `apps/mobile/scripts/ios-native.sh`

**Tests** `apps/mobile/scripts/ios-native-smoke.ts` `.github/workflows/mobile-ios.yml`

**Evidence** Commit 3f7cc8ed5 (2026-12-13, port of the eight remaining Android native modules); brain/architecture/mobile-native.md.

**Revisit** If the iOS modules move to separate dynamic frameworks.
