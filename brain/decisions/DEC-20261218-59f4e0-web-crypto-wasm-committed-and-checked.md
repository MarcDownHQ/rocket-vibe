# DEC-20261218-59f4e0 The crypto wasm is committed and checked against its sources

**Kind** Rule

**Status** active

**Who** unknown, implemented in c7a0f7c5f by the implementing agent.

**When** 2026-10-09

**What** The `rv-crypto-web` wasm and its bindings are committed under `src/crypto/wasm/` with a manifest of source digests; `npm run build` starts with `crypto-assets.mjs`, which refuses a committed wasm whose sources changed, `npm run crypto:build` rebuilds it reproducibly in Docker, and the web-crypto workflow rebuilds it and fails when the result differs from the committed files.

**Why** Ordinary web and server builds need no Rust wasm toolchain, while a stale engine cannot ship silently.

**Where** `apps/web/scripts/crypto-assets.mjs#sourceDigest` `apps/web/scripts/build-crypto.mjs` `apps/web/src/crypto/wasm/manifest.json` `apps/web/src/crypto/wasm/rv_crypto_web.js` `apps/web/src/crypto/wasm/rv_crypto_web.d.ts` `apps/web/src/crypto/wasm/rv_crypto_web_bg.wasm` `apps/web/src/crypto/wasm/rv_crypto_web_bg.wasm.d.ts` `crates/rv-crypto-web/docker/Dockerfile` (the pinned build image; its wasm-bindgen CLI version must equal the crate pin)

**Tests** `.github/workflows/web-crypto.yml` (npm run crypto:build then git diff --exit-code on src/crypto)

**Evidence** c7a0f7c5f (2026-10-09); brain/architecture/web-client.md, 'Build, run and release'.

**Revisit** If the wasm toolchain becomes available in every build environment, or the digest check refuses builds that are in fact current.
