# DEC-20261218-f59146 Upload state shows in the room or thread it targets

**Kind** Rule

**Status** active

**Who** Unknown; implemented in acd17676b and 0f4220972.

**When** 2026-07-29

**What** Each queued file shows one line where it is going (the room, or the thread's own band): waiting, sending N %, or failed with Retry, and Discard on every line; refusals before upload (size, type, encrypted files disabled) carry their code as data and become a sentence only in fileValidation.

**Why** A file must never vanish silently or appear in the wrong conversation, and the room composer and the share screen must word one refusal the same way.

**Where** `apps/mobile/ui/fileProgress.ts#useFileProgress` `apps/mobile/ui/uploadBands.tsx` `apps/mobile/ui/fileValidation.ts#validationMessage`

**Tests** `apps/mobile/lib/uploadQueue.test.ts`

**Evidence** Commits acd17676b (2026-07-29), e6065596c (2026-07-31, one source per concept), 0f4220972 (2026-10-06, files in a thread); brain/features/uploads.md.

**Revisit** If uploads gain a global transfer screen.
