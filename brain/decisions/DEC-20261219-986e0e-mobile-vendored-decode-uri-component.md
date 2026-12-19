# DEC-20261219-986e0e Mobile ships a CommonJS copy of decode-uri-component 0.5.1

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the security scan to be fixed (2026-12-19); the implementing agent chose to vendor the fixed release rather than leave the finding or replace expo-router's query parser.

**When** 2026-12-19

**What** `apps/mobile/vendor/decode-uri-component/index.js` is decode-uri-component 0.5.1 with its single `export default` turned into `module.exports`, under the package's MIT licence. `apps/mobile/package.json` depends on it as `file:./vendor/decode-uri-component` and overrides every `decode-uri-component` with `$decode-uri-component`, so query-string 7, which expo-router uses to parse deep-link query strings, gets the fixed decoder.

**Why** Every expo-router 57 release requires query-string 7, which requires `decode-uri-component ^0.2.2`. 0.2.2 has a HIGH denial-of-service advisory on malformed percent-encoding, and the only fixed release, 0.5.1, is ESM-only: query-string 7's `require` would get a module object and throw. Upgrading query-string to 10 would swap expo-router's deep-link parser for a three-majors-newer ESM one. The override is written as `$decode-uri-component` because npm resolves a `file:` override relative to the package that asks for it. 0.5.1 no longer turns `+` into a space; query-string 7 does that itself before decoding query values.

**Where** `apps/mobile/vendor/decode-uri-component/index.js` `apps/mobile/vendor/decode-uri-component/package.json` `apps/mobile/vendor/decode-uri-component/license` `apps/mobile/package.json` `apps/mobile/package-lock.json`

**Tests** `.repo/test` runs the mobile gate (clean npm ci, tsc, lint, unit tests), which passed on 2026-12-19 with an Android expo export; query-string parsed through the vendored copy under Node, and trivy reported no HIGH or CRITICAL finding.

**Evidence** CVE-2026-118664 (decode-uri-component < 0.5.1); query-string 7.1.3 `index.js` requires the package and calls it as a function.

**Revisit** When expo-router stops depending on query-string 7 or decode-uri-component ships a fixed CommonJS release: drop the vendored copy, the dependency and the override.
