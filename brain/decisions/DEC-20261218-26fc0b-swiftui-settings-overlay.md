# DEC-20261218-26fc0b SwiftUI settings are an overlay of the window

**Kind** Rule

**Status** active

**Who** unknown, recorded in f9b97dc32.

**When** 2026-10-07

**What** SwiftUI settings draw as an overlay of the main window, and Command-comma opens it through a CommandGroup replacing .appSettings, not a Settings scene.

**Why** The Settings scene opened a separate narrow window that could not take the categorised layout nor close on an outside click; the overlay matches the GTK dialog.

**Where** `apps/desktop/macos/Sources/RocketVibe/RocketVibeApp.swift#appSettings`; `apps/desktop/macos/Sources/RocketVibe/SettingsView.swift`; `apps/desktop/macos/Sources/RocketVibeKit/Settings.swift`.

**Tests** `.github/workflows/desktop-swiftui.yml` `apps/desktop/macos/Tests/RocketVibeKitTests/SettingsTests.swift`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. No dedicated test.

**Revisit** If SwiftUI's Settings scene supports dismissal by outside click.
