# DEC-20261218-16d0fc Code is English and stored French names were migrated

**Kind** ADR

**Status** active

**Who** Not recorded who asked; implemented on branch chore/english (79ea7692a, 0dd3a645d, 7a9882bd0).

**When** 2026-10-04

**What** Code, comments, docs and stored names share one English vocabulary: migration 0016 renames mobile tables, columns and values in place, SecureStore keys move on first read (new written before old deleted), and names outside the app's control keep a one-release alias (old `salon/` links, native ReponseNotifReceiver and RattrapagePushWorker classes, the `rv_reponse` reply key, the `rattrapage-push-` work prefix).

**Why** A name in the brain, the mobile code and the desktop code then means the same thing with no French glossary, and an upgrade keeps sessions, local data, language and pending sends.

**Where** `apps/mobile/db/migrations/0016_english_names.sql` `apps/mobile/db/migrations/meta/0016_snapshot.json` `apps/mobile/lib/storageKeys.ts#readMovedKey` `apps/mobile/lib/storageKeys.ts#readMovedKeySync` `apps/mobile/app/+native-intent.tsx#redirectSystemPath` `apps/mobile/plugins/with-fcm-deeplink.js#LEGACY_CATCH_UP_WORK_PREFIX` `apps/mobile/lib/roomLink.ts#withEnglishRoomPath` `apps/mobile/lib/storedRecords.ts#parseSession` `apps/mobile/app/native.tsx`

**Tests** `apps/mobile/db/schema.test.ts` migrates a French-named database; `apps/mobile/lib/storageKeys.test.ts`; `apps/mobile/plugins/with-fcm-deeplink.test.mjs` checks the legacy native names `apps/mobile/lib/roomLink.test.ts` `apps/mobile/lib/storedRecords.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Repository and process'. 79ea7692a (2026-10-04). Legacy names listed in brain/glossary.md#legacy-french-names.

**Revisit** Drop the one-release aliases once no installed build can hold old links, notifications or WorkManager jobs.

**Alternatives** Freezing stored names in French behind an English code layer.

**Consequences** Migration 0016 and the moved-key reads must stay as long as an older install may upgrade.
