# DEC-20261218-33f433 macOS bundles are Developer ID signed with the hardened runtime and minimal entitlements

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent in 8dbf9f30e (GTK) and 0693123fc (SwiftUI).

**When** 2026-09-25

**What** Both macOS apps ship as a signed .app in a DMG, Developer ID with the hardened runtime and a timestamp when `MACOS_SIGN_IDENTITY` is set and ad hoc otherwise, notarized and stapled by CI, for macOS 15 or later; the GTK bundle is `com.rocketvibe.app` and the SwiftUI one `com.rocketvibe.app.swiftui` so both install side by side; entitlements are only the microphone and camera (voice messages, calls, the rv-voice sidecar signed with the same), plus `allow-jit` on the GTK bundle because GStreamer's orc compiles its audio kernels at run time.

**Why** Gatekeeper refuses an unnotarized download, the hardened runtime is required for notarization, and every extra entitlement widens what a compromised process may do.

**Where** `apps/desktop/data/macos/Info.plist` `apps/desktop/data/macos/entitlements.plist` `apps/desktop/macos/data/Info.plist` `apps/desktop/macos/data/entitlements.plist` `apps/desktop/scripts/package-macos.sh` `apps/desktop/macos/scripts/package.sh`

**Tests** `.github/workflows/desktop.yml` and `.github/workflows/desktop-swiftui.yml` sign, verify (codesign --verify --deep --strict), notarize and staple the DMGs

**Evidence** Commits 8dbf9f30e (Developer ID signing, 2026-09-25), 0693123fc (SwiftUI package script, 2026-09-29), 08042890a (camera entitlement for calls, 2026-09-30); the allow-jit reason is the comment in the GTK entitlements. No dedicated test beyond the CI signing steps.

**Revisit** If the apps move to the Mac App Store (sandbox entitlements) or the GTK build drops GStreamer.
