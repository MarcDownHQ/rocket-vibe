# DEC-20261218-1e63ed Android first, distributed by sideload

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-07-09

**What** The mobile app targets Android first and is distributed as a locally built APK (sideload, GitHub releases), never through the Play Store; the iOS build comes from the same Expo project, is checked by a simulator launch and reaches internal testers through TestFlight (DEC-20261225-fa8294).

**Why** No store review, no trademark risk on a client of someone else's product, and no account fees; an iOS simulator launch catches framework mismatches that still compile.

**Where** `apps/mobile/app.json` carries the Android package and versionCode; `apps/mobile/scripts/ios-simulator-launch.sh` runs the iOS launch check; `apps/mobile/app/app-update.tsx`; `apps/mobile/ui/appUpdates.tsx`; `apps/mobile/scripts/ios-simulator-build.sh`; `apps/mobile/scripts/ios-placeholder-google-services.mjs`; `apps/mobile/scripts/ios-chat-smoke.sh`; `apps/mobile/e2e/ios-mattermost.sh`.

**Tests** `.github/workflows/mobile.yml` builds the APK; `.github/workflows/mobile-ios.yml` builds and launches the iOS simulator app; `apps/mobile/scripts/ios-chat-smoke.ts`.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Roadmap 687585f4c (2026-07-09).

**Revisit** If the app is to be published to a store or used by people who cannot sideload.
