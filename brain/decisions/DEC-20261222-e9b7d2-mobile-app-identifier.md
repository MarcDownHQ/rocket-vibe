# DEC-20261222-e9b7d2 The phone apps are dev.marcdown.rocketvibe

**Kind** Rule

**Status** active

**Who** The maintainer chose the identifier, for iOS and Android only, and on 2026-12-24 a new Firebase project for it.

**When** 2026-12-22

**What** The iOS bundle and the Android package are `dev.marcdown.rocketvibe`. The desktop apps keep `com.rocketvibe.app`, on which their D-Bus name, launcher entries and login items rest. Firebase apps under this identifier live in the project `rocketvibe-1e913`, without Analytics; `rocket-vibe` only serves the former package.

**Why** The identifier should name a domain the maintainers own, and it cannot change once the app is in a store. Android treats a new package as another app: the installed one keeps its data and its updater refuses the new package, so users install it by hand and sign in again.

**Where** `apps/mobile/app.json`; `apps/mobile/e2e/flows/**`; `apps/mobile/modules/crypto-native/ios/DeviceStore.swift`; `apps/mobile/modules/whatsapp/ios/WhatsAppDelegate.swift`; `apps/mobile/scripts/ios-chat-smoke.sh`; `apps/mobile/plugins/with-ios-push.test.mjs`; `apps/mobile/README.md`; `docs/PUSH.md`.

**Tests** `apps/mobile/plugins/with-ios-push.test.mjs`; `.github/workflows/mobile.yml` builds the Android app against the Firebase file.

**Evidence** Both apps are registered in `rocketvibe-1e913`; a dry-run send with its service account was accepted. A server holds one service account, so once it switches, the former app is no longer notified.

**Revisit** Never once published.
