# DEC-20261218-fdded7 The mobile i18n catalogue is typed against French

**Kind** Rule

**Status** active

**Who** unknown, implemented in b03d27326.

**When** 2026-07-13

**What** The French catalogue defines the translation keys and English is typed `Record<TranslationKey, string>`, so the compiler rejects a missing or extra key.

**Why** A forgotten translation is caught at compile time rather than shown as a raw key.

**Where** `apps/mobile/ui/messages.ts#TranslationKey`; `apps/mobile/ui/i18n.ts`.

**Tests** `.github/workflows/mobile.yml` runs tsc; `apps/mobile/ui/messages.test.ts` checks both catalogues.

**Evidence** Moved from brain/decisions.md, section 'Mobile platform constraints'. Introduced with the EN/FR foundation in b03d27326 (2026-07-13).

**Revisit** If a third language is added that should not block on French keys.
