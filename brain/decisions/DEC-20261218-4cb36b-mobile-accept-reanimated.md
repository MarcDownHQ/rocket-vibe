# DEC-20261218-4cb36b react-native-reanimated is accepted

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-07-09

**What** react-native-reanimated stays a dependency of the mobile app.

**Why** It costs RAM, but expo-router depends on it directly; dropping it would mean dropping expo-router.

**Where** `apps/mobile/package.json`.

**Tests** `.github/workflows/mobile.yml`.

**Evidence** Moved from brain/decisions.md, section 'Mobile platform constraints'. Roadmap 687585f4c (2026-07-09). No dedicated test.

**Revisit** If expo-router stops depending on reanimated.
