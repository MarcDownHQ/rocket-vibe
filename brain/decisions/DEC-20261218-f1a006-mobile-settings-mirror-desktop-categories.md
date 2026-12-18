# DEC-20261218-f1a006 Mobile settings mirror the desktop's categories

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 3990b709c.

**When** 2026-10-07

**What** Settings is a list of the desktop sidebar's categories, in the same order with the same icons, each opening a full page; a category shows only when it has content for the current account and server, decided by one pure function.

**Why** Parity: one mental map across the apps, and no empty page for a server that offers nothing in a category.

**Where** `apps/mobile/app/settings/index.tsx` `apps/mobile/app/settings/[category].tsx` `apps/mobile/ui/settingsCategories.ts#visibleCategories` `apps/mobile/ui/settingsSections.tsx`

**Tests** `apps/mobile/ui/settingsCategories.test.ts`

**Evidence** Commit 3990b709c (2026-10-07, settings in categories); brain/features/settings.md.

**Revisit** If the desktop settings change their categories.
