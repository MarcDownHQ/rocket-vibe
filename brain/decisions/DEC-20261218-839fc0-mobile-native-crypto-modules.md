# DEC-20261218-839fc0 Heavy mobile work uses native modules, E2EE through quick-crypto

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-07-09

**What** Heavy computation (crypto, compression, image) uses a native module rather than a pure-JS polyfill; E2EE imports crypto and buffer, which Metro aliases to react-native-quick-crypto on device while Node tests resolve them to node:crypto, and the used API surface is pinned by types.

**Why** Pure-JS crypto is slow on phones, expo-crypto has no RSA, and since tests never run quick-crypto itself a type-level surface check catches an API it lacks.

**Where** `apps/mobile/lib/e2e/crypto.ts`; `apps/mobile/metro.config.js`; `apps/mobile/lib/e2e/surfaceQuickCrypto.ts#surfaceUsedByCryptoTs`; `apps/mobile/providers/slackCanvas.ts`.

**Tests** `apps/mobile/lib/e2e/surfaceQuickCrypto.test.ts`; `apps/mobile/lib/e2e/crypto.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Mobile platform constraints'. Roadmap 687585f4c (2026-07-09) names react-native-quick-crypto.

**Revisit** If quick-crypto is abandoned or Expo ships a native crypto with RSA-OAEP and AES-GCM.
