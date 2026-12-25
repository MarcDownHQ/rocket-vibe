# DEC-20261222-6246cd The app is called RocketVibe

**Kind** Rule

**Status** active

**Who** The maintainer chose the name and asked for it everywhere. Which identifiers stay is an agent default.

**When** 2026-12-22

**What** Every name a person reads is `RocketVibe`: launcher, windows, logotype, notifications, permission texts, installers, app bundles, website and README titles. Machine identifiers keep `rocket-vibe`: the repository and packages, executables, release file names, data directories, databases, the Windows `Run` value, the MCP server name and the `appName` of Rocket.Chat push tokens. A macOS launch agent written for the former bundle is pointed at the new one, and the Windows installer deletes the former shortcuts.

**Why** The hyphenated name looked poor on screen. Renaming the identifiers would lose local data, stop older versions from finding updates and stop push on servers whose `docker/patch-push.mjs` routes on `appName: rocket-vibe`.

**Where** `apps/mobile/app.json`; `apps/mobile/ui/kit.tsx`; `apps/desktop/crates/rv-gtk/src/widgets.rs`; `apps/desktop/data/com.rocketvibe.app.desktop`; `apps/desktop/data/macos/Info.plist`; `apps/desktop/data/windows/rocket-vibe.iss`; `apps/desktop/macos/data/Info.plist`; `apps/desktop/scripts/package-macos.sh`; `apps/desktop/macos/scripts/package.sh`; `website/src/data/site.ts`. `apps/desktop/crates/rv-native/src/macos_shell.rs`; `apps/desktop/crates/rv-core/src/i18n.rs`; `apps/desktop/crates/rv-gtk/src/chat.rs`; `apps/desktop/crates/rv-gtk/src/macos.rs`; `apps/desktop/crates/rv-gtk/src/main.rs`; `apps/desktop/crates/rv-desktop/src/mcp/chat.rs`; `apps/desktop/crates/rv-gtk/src/notifier.rs`; `apps/desktop/crates/rv-gtk/src/notifier/custom.rs`; `apps/desktop/crates/rv-desktop/src/secrets.rs`; `apps/desktop/crates/rv-gtk/src/smoke.rs`; `apps/desktop/crates/rv-gtk/src/window.rs`; `apps/desktop/crates/rv-native/src/macos_impl.rs`; `apps/desktop/crates/rv-native/src/windows_shell.rs`; `apps/desktop/data/windows/installer-preview.iss`; `apps/desktop/macos/Sources/RocketVibe/ChatView.swift`; `apps/desktop/macos/Sources/RocketVibe/Gallery.swift`; `apps/desktop/macos/Sources/RocketVibe/Notifier.swift`; `apps/desktop/macos/Sources/RocketVibe/RocketVibeApp.swift`; `apps/desktop/macos/Sources/RocketVibe/Theme.swift`; `apps/desktop/scripts/install.sh`; `apps/mobile/app/_layout.tsx`; `apps/mobile/modules/app-updater/android/src/main/res/values-fr/strings.xml`; `apps/mobile/modules/app-updater/android/src/main/res/values/strings.xml`; `apps/mobile/modules/app-updater/ios/RVStoreUpdates.podspec`; `apps/mobile/modules/archive/ios/RVArchive.podspec`; `apps/mobile/modules/crypto-native/ios/RVCryptoNative.podspec`; `apps/mobile/modules/downloads/ios/RVDownloads.podspec`; `apps/mobile/modules/exact-alarms/ios/RVReminderAlerts.podspec`; `apps/mobile/modules/fcm-token/ios/FcmToken.podspec`; `apps/mobile/modules/voice/ios/RVVoice.podspec`; `apps/mobile/modules/web-cookies/ios/RVWebCookies.podspec`; `apps/mobile/modules/whatsapp/ios/RVWhatsApp.podspec`; `apps/mobile/plugins/ios-notification-service/NotificationService.swift`; `apps/mobile/plugins/with-fcm-deeplink.js`; `apps/mobile/scripts/ios-chat-smoke.sh`; `apps/mobile/scripts/ios-chat-smoke.ts`; `apps/mobile/scripts/ios-native-smoke.ts`; `apps/mobile/scripts/ios-simulator-build.sh`; `apps/mobile/scripts/ios-simulator-launch.sh`; `apps/mobile/ui/messages.ts`; `apps/mobile/ui/theme.ts`; `apps/server/src/push.rs`; `apps/web/src/native-strings.generated.json`; `apps/web/src/notifications.ts`; `crates/rv-whatsapp/engine/src/engine.rs`; `website/src/layouts/Base.astro`; `apps/web/dist/**`.

**Tests** The login entry test in `apps/desktop/crates/rv-native/src/lib.rs`; `.github/workflows/desktop.yml` and `.github/workflows/desktop-swiftui.yml` launch the renamed bundles; `.github/workflows/mobile-ios.yml` builds the renamed Xcode project.

**Evidence** Maintainer's request, 2026-12-22.

**Revisit** If an identifier above can move with a migration.
