# DEC-20261218-df5527 Browser E2EE runs the mobile orchestration, generated rather than ported

**Kind** Rule

**Status** active

**Who** The maintainer requested browser E2EE through the shared engine (DEC-20261218-79afef); generating the orchestration from mobile instead of porting it was the implementing agent's choice, implemented in c7a0f7c5f.

**When** 2026-10-09

**What** `scripts/sync-crypto.mjs` copies the mobile Vibez provider's crypto orchestration (storage, identity, peers, groups, conversations, quotes, withdrawals, recovery, history and its backup, storage key, validation, emoji) into `src/crypto/shared/` and generates `schema.generated.ts` and `bridge-types.ts` from `protocol.generated.ts` and `modules/crypto-native/index.ts` at every build, refusing a changed schema; the browser supplies only `browserBridge` (the wasm worker standing in for the native module), the transport and the access wrapper, and `protocol.ts` reexports the same generated wire contract.

**Why** One orchestration for Android and the browser keeps their MLS behaviour identical and lets a fix land once; a hand port would drift.

**Where** `apps/web/scripts/sync-crypto.mjs` `apps/web/src/crypto/shared/*` `apps/web/src/crypto/schema.generated.ts#nativeSchema` `apps/web/src/crypto/bridge-types.ts` `apps/web/src/crypto/bridge.ts#browserBridge` `apps/web/src/crypto/access.ts#cryptoAccess` `apps/web/src/crypto/transport.ts#CryptoTransport` `apps/web/src/crypto/file-descriptors.ts#nativeFileAttachments` `apps/web/src/protocol.ts`

**Tests** `apps/web/tests/desktop-crypto.mjs` `apps/web/tests/crypto-browser.mjs` `.github/workflows/web-client.yml` (git diff --exit-code on src/crypto after npm run build)

**Evidence** c7a0f7c5f (2026-10-09); brain/architecture/web-client.md, 'Build, run and release'.

**Revisit** If the mobile orchestration starts depending on React Native APIs the browser lacks, or the browser needs behaviour Android must not have.
