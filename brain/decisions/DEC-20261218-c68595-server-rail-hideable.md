# DEC-20261218-c68595 The server rail can be hidden and is shown by default

**Kind** Rule

**Status** superseded

**Who** unknown, recorded in 043387c75.

**When** 2026-10-09

**What** Settings, Accounts carries Hide the server bar, off by default in every app; hidden, that page still switches and adds accounts, and the choice is device-wide (SecureStore on mobile, one config file GTK and SwiftUI share).

**Why** An install keeps its rail and the other accounts' unread dots until someone opts out, which is useful with a single server.

**Where** `apps/mobile/ui/serverRailSetting.ts#useServerRailHidden`; `apps/desktop/crates/rv-gtk/src/settings.rs`; `apps/desktop/macos/Sources/RocketVibe/SettingsView.swift`.

**Tests** `.github/workflows/mobile.yml`; `.github/workflows/desktop.yml`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. No dedicated test.

**Revisit** If the rail gains features that must stay reachable when hidden.
