# DEC-20261218-8a128d The web client keeps the notices of what it bundles

**Kind** Rule

**Status** active

**Who** unknown, implemented in 6eda44807 (fonts, icons, npm notices) and c7a0f7c5f (wasm crate notices).

**When** 2026-10-08

**What** Every third-party component bundled in the browser client has its licence text in the source: npm packages through `scripts/licenses.mjs` into `third-party.generated.ts` (checked current by CI), the Noto font's OFL and build licence, the Adwaita icons' COPYING files and the Rust crates in the crypto wasm through `crypto-licenses.py` into `wasm/LICENSES.txt`; `licenses.ts` gathers them into one text.

**Why** The server binary redistributes MIT, Apache-2.0, OFL, LGPL and CC BY-SA material, whose terms require their notices to travel with it.

**Where** `apps/web/src/licenses.ts#licenses` `apps/web/src/third-party.generated.ts#thirdParty` `apps/web/scripts/crypto-licenses.py` `apps/web/src/crypto/wasm/LICENSES.txt` `apps/web/src/fonts-native/LICENSE` `apps/web/src/fonts-native/OFL.txt`

**Tests** `.github/workflows/web-client.yml` (git diff --exit-code on third-party.generated.ts after npm run build)

**Evidence** 6eda44807 (2026-10-08), c7a0f7c5f (2026-10-09); brain/architecture/web-client.md says the fonts, icons, emoji and sounds retain their licences. As of 2026-12-19 nothing imports `licenses.ts`, so the gathered text is not in `dist/` nor shown by any screen; no dedicated test exists.

**Revisit** Now: wire `licenses` into Settings > About (an unused export ships no notice); later, when a bundled dependency changes licence family.
