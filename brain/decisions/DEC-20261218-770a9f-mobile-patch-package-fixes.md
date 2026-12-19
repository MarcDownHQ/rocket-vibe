# DEC-20261218-770a9f Upstream native bugs are patched with patch-package at install

**Kind** Rule

**Status** active

**Who** unknown, implemented with the Android share target in 1a4957bd9.

**When** 2026-07-12

**What** A crash inside a dependency's native code is fixed by a `patches/<package>+<version>.patch` applied by `patch-package` in `postinstall`; the expo-share-intent patch guards an empty or incomplete ContentProvider cursor and falls back to the URI's last segment for the file name.

**Why** The upstream module called `getString` on an unpositioned cursor and crashed the whole app when another app shared a file without name or size metadata; a pinned patch fixes it without forking the module.

**Where** `apps/mobile/patches/expo-share-intent+8.0.1.patch` `apps/mobile/package.json`

**Tests** `.github/workflows/mobile.yml` runs npm ci, whose postinstall step fails when a patch no longer applies

**Evidence** patch-package arrived in 1a4957bd9 (2026-07-12, Android share target); the patch was extended in b9de27342 (2026-09-29, a share reaches the app from a cold start). No dedicated test.

**Revisit** When expo-share-intent is upgraded: drop the patch if upstream fixed the cursor handling.
