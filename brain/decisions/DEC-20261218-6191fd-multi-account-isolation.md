# DEC-20261218-6191fd Several servers and accounts side by side, isolated

**Kind** Rule

**Status** active

**Who** unknown, implemented in f579c4ec5.

**When** 2026-07-10

**What** Tokens and SQLite databases are kept per (server, account): rooms, previews and unread counts are account data, and signing out of one account never touches another.

**Why** People use several servers and accounts; shared storage would let one sign-out or one account's data leak into another.

**Where** `apps/mobile/lib/storageKeys.ts#sessionStorageKey`; `apps/mobile/lib/sessionStore.ts`; `apps/mobile/db/fileName.ts#databaseFileName`. `apps/mobile/db/databaseUpgrade.ts#claimDatabase` `apps/mobile/db/legacyDatabase.ts#prepareDatabase` `apps/mobile/lib/nativePushNavigation.ts#nativePushMatches`; `apps/desktop/macos/Sources/RocketVibeKit/MediaStore.swift#MediaFileCache`; `packages/provider-api/src/session.ts#Session`

**Tests** `apps/mobile/lib/storageKeys.test.ts`; `apps/mobile/db/fileName.test.ts`. `apps/mobile/db/databaseUpgrade.test.ts` `apps/mobile/lib/nativePushNavigation.test.ts`; `apps/desktop/macos/Tests/RocketVibeKitTests/MediaFileCacheTests.swift`

**Evidence** Moved from brain/decisions.md, section 'Product scope'. First server registry in f579c4ec5.

**Revisit** If accounts ever need to share data (for example a unified inbox store).
