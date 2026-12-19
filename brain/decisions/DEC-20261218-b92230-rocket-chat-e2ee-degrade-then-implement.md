# DEC-20261218-b92230 Rocket.Chat E2EE: degrade cleanly first, then implement

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-07-10

**What** Encrypted Rocket.Chat rooms first got a degraded mode (lock icon, hidden preview, placeholder, disabled composer, generic notification), which remains the fallback while the key is locked; the apps now decrypt and encrypt messages and files once the E2E password unlocks the key.

**Why** Only 1 room out of 25 is encrypted on the target server and the crypto would have taken weeks, while the server rejects plaintext in an encrypted room, so a clean refusal had to come first.

**Where** `apps/mobile/lib/e2e/engine.ts`; `apps/mobile/lib/e2e/crypto.ts`; `apps/desktop/crates/rv-core/src/e2e.rs`. `apps/desktop/crates/rv-gtk/src/unlock.rs` `apps/mobile/lib/e2e/mentions.ts#mentionsE2E`; `apps/desktop/macos/Sources/RocketVibe/RoomView.swift#UnlockSheet`; `packages/provider-api/src/crypto.ts`; `apps/mobile/ui/e2e.ts`; `apps/mobile/app/unlock-e2e.tsx`; `apps/mobile/ui/fileEncryption.ts`; `apps/mobile/ui/notifications.tsx`

**Tests** `apps/mobile/lib/e2e/engine.test.ts`; `apps/mobile/lib/e2e/crypto.test.ts`. `apps/mobile/lib/e2e/mentions.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Degrade decision 0ae02c5e4 (2026-07-10); decryption landed in 0304124a0 (2026-07-13).

**Revisit** If more rooms on the target server become encrypted or Rocket.Chat changes its E2EE format.
