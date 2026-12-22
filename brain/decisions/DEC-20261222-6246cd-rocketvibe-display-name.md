# DEC-20261222-6246cd The app is called RocketVibe

**Kind** Rule

**Status** active

**Who** The maintainer chose the name and asked for it everywhere. Which identifiers stay is an agent default.

**When** 2026-12-22

**What** Every name a person reads is `RocketVibe`: launcher, windows, logotype, notifications, permission texts, installers, app bundles, website and README titles. Machine identifiers keep `rocket-vibe`: the repository and packages, executables, release file names, data directories, databases, the Windows `Run` value, the MCP server name and the `appName` of Rocket.Chat push tokens.

**Why** The hyphenated name looked poor on screen. Renaming the identifiers would lose local data, stop older versions from finding updates and stop push on servers whose `docker/patch-push.mjs` routes on `appName: rocket-vibe`.

**Where** `apps/mobile/app.json`; `apps/mobile/ui/kit.tsx`; `apps/desktop/crates/rv-gtk/src/widgets.rs`; `apps/desktop/data/com.rocketvibe.app.desktop`; `apps/desktop/data/macos/Info.plist`; `apps/desktop/data/windows/rocket-vibe.iss`; `apps/desktop/macos/data/Info.plist`; `apps/desktop/scripts/package-macos.sh`; `apps/desktop/macos/scripts/package.sh`; `website/src/data/site.ts`. `apps/desktop/crates/rv-native/src/macos_shell.rs` points a launch agent written for `rocket-vibe.app` at the new bundle, and the Windows installer deletes the former shortcuts.

**Tests** `login_entries_start_in_the_background` in `apps/desktop/crates/rv-native/src/lib.rs`; `.github/workflows/desktop.yml` and `.github/workflows/desktop-swiftui.yml` launch the renamed bundles; `.github/workflows/mobile-ios.yml` builds the renamed Xcode project.

**Evidence** Maintainer's request, 2026-12-22.

**Revisit** If an identifier above can move with a migration.
