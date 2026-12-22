# DEC-20261218-2405cc Native customisation goes through config plugins and local modules

**Kind** ADR

**Status** active

**Who** The maintainer.

**When** 2026-07-09

**What** `android/` and `ios/` are gitignored; every native customisation is an Expo config plugin in apps/mobile/plugins or a local module in apps/mobile/modules, and a native change needs a dev-client rebuild.

**Why** SDK 57's expo prebuild wipes and regenerates the native projects by default, so a hand edit there would be lost.

**Where** `apps/mobile/plugins/*.js`; `apps/mobile/plugins/ios-notification-service/**`; `apps/mobile/modules/**`; `apps/mobile/app.json` lists the plugins.

**Tests** `apps/mobile/plugins/*.test.mjs`.

**Evidence** Moved from brain/decisions.md, section 'Mobile platform constraints'. Roadmap 687585f4c (2026-07-09).

**Revisit** If Expo stops regenerating native projects on prebuild.

**Alternatives** Committing and hand-maintaining the generated android/ and ios/ projects.

**Consequences** Each plugin is tested on its generated output; native changes cost a full rebuild rather than a Metro reload.
