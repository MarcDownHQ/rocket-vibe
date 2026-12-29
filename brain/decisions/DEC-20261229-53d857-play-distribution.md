# DEC-20261229-53d857 Play distribution

**Kind** ADR

**Status** active

**Who** The maintainer chose to keep the current integrations and omit the APK updater from Google Play. The agent chose an opt-in Gradle property and a check of the built bundle.

**When** 2026-12-29

**What** Add a local signed Android App Bundle for Google Play alongside the GitHub APK in DEC-20261218-1e63ed. Only the Play build excludes the native APK installer. Both use the same application ID, version code and integration controls. Building does not enroll a signing key or upload a release.

**Why** Google Play delivers updates itself. Removing the updater from native linking also removes its install permission and components. The optional module already controls whether the app checks GitHub and offers installation.

**Where** `apps/mobile/package.json` defines the build and verification commands. `apps/mobile/app.json` registers `apps/mobile/plugins/with-play-distribution.js#configurePlay`. `apps/mobile/scripts/check-play-bundle.py` checks the final manifest, DEX files and both React Native libraries. The agent kept both Android architectures because an x86_64 emulator advertised ARM compatibility but could not load React Native from the arm64-only bundle.

**Tests** `apps/mobile/plugins/with-play-distribution.test.mjs` checks generation and rejection of artifacts containing the installer. Run the signed bundle build and check the regular APK manifest separately.

**Evidence** [Google Play permissions policy](https://support.google.com/googleplay/android-developer/answer/9888170) and the existing Android installer in `apps/mobile/modules/app-updater/android/src/main/AndroidManifest.xml`.

**Revisit** If the Android distribution channels need separate package identities, or Expo changes its module exclusion mechanism.

**Alternatives** Removing the updater from every build loses the GitHub installation path. Hiding only the settings card leaves the installer and permission in the Play artifact.

**Consequences** Updates across channels require compatible signing keys and an increasing version code. The existing mobile release workflow still publishes only the GitHub APK. Play enrollment and publication are separate operations.
