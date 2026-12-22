# DEC-20261218-da1da8 A settled upload deletes only the app's own copy

**Kind** Rule

**Status** active

**Who** Unknown; implemented in acd17676b.

**When** 2026-07-29

**What** When an upload settles, the local file is deleted only if it lies in the app's cache (deleteIfTemporary), never a file the user picked or shared from elsewhere.

**Why** Uploads come from the app's own copies (encrypted, reduced, recorded) and from user files; deleting by habit would destroy a user's original.

**Where** `apps/mobile/ui/temporaryFiles.ts#deleteIfTemporary`

**Tests** `apps/mobile/lib/uploadQueue.test.ts` `.github/workflows/mobile.yml` run the upload queue around it; no dedicated test exercises the cache check.

**Evidence** Commit acd17676b (2026-07-29, uploads file_id work); brain/features/uploads.md, Temporary files only.

**Revisit** If the app stops copying files into its cache before upload.
