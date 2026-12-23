# DEC-20261222-4e747a The iOS app uses the UIKit scene life cycle

**Kind** Rule

**Status** active

**Who** Agent default, implemented in 4d9970df3; the maintainer asked for it to be merged if still relevant.

**When** 2026-12-22

**What** A config plugin gives the generated iOS app a single-window scene manifest and a scene delegate, and React Native starts in the scene's window. The delegate forwards links, user activities and app-state changes to the AppDelegate.

**Why** Apple's TN3187 makes the scene life cycle mandatory for apps built with the iOS 27 SDK: without it they fail to launch. Expo 57's template still creates its window in the AppDelegate.

**Where** `apps/mobile/plugins/with-ios-scene.js`; `apps/mobile/plugins/ios-scene.swift`; `apps/mobile/app.json`.

**Tests** `apps/mobile/plugins/with-ios-scene.test.mjs`; `.github/workflows/mobile-ios.yml` builds the app and launches it in a simulator.

**Evidence** 4d9970df3 and a66b8f317 (2026-12-16). Expo 57.0.4's bundled template has no scene delegate.

**Revisit** When Expo's template adopts scenes: drop the plugin.
