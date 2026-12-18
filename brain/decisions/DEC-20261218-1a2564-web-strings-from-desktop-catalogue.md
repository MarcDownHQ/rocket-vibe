# DEC-20261218-1a2564 The web client reuses the desktop's string catalogue

**Kind** Rule

**Status** active

**Who** unknown, implemented in be807072f by the implementing agent under the maintainer's parity rule.

**When** 2026-10-09

**What** `scripts/sync-strings.mjs` extracts the desktop's English and French catalogue from `rv-core/src/i18n.rs` and the API refusal mappings of bots, workflows and administration into generated JSON at every build, refusing fewer than 500 entries or a changed or empty mapping; `nt` reads that catalogue, `i18n.ts` keeps only the web's own phrases, and `ui-errors.ts` turns an API refusal into a catalogue key per area, with one message for every untrusted-peer or unapproved-device refusal.

**Why** The same wording and translations as GTK without a second catalogue to keep in step; a broken extraction fails the build instead of shipping missing strings.

**Where** `apps/web/scripts/sync-strings.mjs` `apps/web/src/native-strings.generated.json` `apps/web/src/native-errors.generated.json` `apps/web/src/native-i18n.ts#nt` `apps/web/src/i18n.ts#setLanguage` `apps/web/src/ui-errors.ts#apiErrorKey` `apps/web/src/ui-errors.ts#untrustedGroupError`

**Tests** `apps/web/tests/ui-errors.test.ts` `apps/web/tests/translated-errors.mjs` `.github/workflows/web-client.yml` (git diff --exit-code on the generated catalogue)

**Evidence** be807072f (2026-10-09) added the extraction; f3ab699de (2026-10-12) added `ui-errors.ts`; brain/architecture/web-client.md, 'Delivery and design'.

**Revisit** If the desktop catalogue moves to a format the extraction cannot read (Fluent, gettext) or a third language is added.
