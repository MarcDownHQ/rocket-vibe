# DEC-20261218-86bb30 A sheet answers its picker request while staying open

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 6c406ee5a and ad8ecec05.

**When** 2026-07-17

**What** The attach sheet answers the composer through a module request (requestSource) while staying open, the composer closes it after the system picker returns, and a picker launch the view tree rejects is retried (launchPickerWithRetry).

**Why** Android crashes durably (a NullPointerException) when an activity launches while a view is being removed.

**Where** `apps/mobile/app/attach.tsx` `apps/mobile/ui/attachmentSource.ts#requestSource` `apps/mobile/ui/launchPicker.ts#launchPickerWithRetry`

**Tests** `apps/mobile/ui/attachmentSource.test.ts` `apps/mobile/ui/launchPicker.test.ts`

**Evidence** Commits 6c406ee5a (2026-07-12, source menu), ad8ecec05 (2026-07-17, NPE retry), c9e669465 (2026-07-25, the sheet stays open); brain/features/composer.md.

**Revisit** If react-native-screens closes sheets without removing views mid-launch.
