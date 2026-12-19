# DEC-20261218-867722 The app's icons derive from one logo, the notification icon is a white silhouette

**Kind** Rule

**Status** active

**Who** The maintainer retained the unicorn-horn rocket logo; the implementing agent derived the icon set and the notification silhouette from it.

**When** 2026-07-11

**What** Every Android image of the app comes from the unicorn-horn rocket logo rendered from vector: the full composite for `icon.png` and `favicon.png`, an adaptive foreground (motif in the safe zone), a starry indigo background (`#0C0B16`) and a white monochrome layer for Android 13 themed icons, the motif alone for the splash, and a white rocket on transparency as the notification small icon tinted `#FF5FA2`.

**Why** Without its own small icon Android keeps only the launcher icon's alpha and paints a white disc in the status bar; themed icons need a monochrome layer; the Expo placeholder icons had to go.

**Where** `apps/mobile/assets/*.png` `apps/mobile/app.json`

**Tests** `.github/workflows/mobile.yml` builds the app that reads these images; no test checks the images themselves

**Evidence** Commits e8bbe6d44 (2026-07-11, icon set, checked on the emulator's launcher) and caeede691 (2026-07-12, notification icon, which also replaced a home-made channel plugin by expo-notifications' `defaultChannel`); moved into apps/mobile by a04e2e7a5. No dedicated test.

**Revisit** When the brand changes or Android changes its adaptive, themed or notification icon requirements.
