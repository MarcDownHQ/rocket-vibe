# DEC-20261218-202730 Media are reduced at send time and only when smaller

**Kind** Rule

**Status** active

**Who** Unknown; implemented in fce26543b and c6435467a.

**When** 2026-08-01

**What** Picked files wait as chips with a Reduced / Original toggle for reducible images and videos (compressionOffered); reduction happens at send, not at pick, through native modules, and the original is sent when the result is not smaller; shared images get the same treatment.

**Why** Reducing at pick time made the preview reload and spent work on files the user removed; a reduction that grows the file is worse than none.

**Where** `apps/mobile/ui/attachmentQuality.ts#compressionOffered` `apps/mobile/ui/prepareAttachment.ts#compressImageIfUseful` `apps/mobile/ui/stagedAttachments.tsx#StagedAttachments` `apps/mobile/ui/attachmentPreview.tsx`

**Tests** `apps/mobile/ui/attachmentQuality.test.ts`

**Evidence** Commits fce26543b (2026-08-01, quality choice), 1a4957bd9 (2026-07-12, share target compression), c6435467a (2026-09-29, attachments wait as chips); brain/features/uploads.md and composer.md.

**Revisit** If servers start reducing media themselves.
