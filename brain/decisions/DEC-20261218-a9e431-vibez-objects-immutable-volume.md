# DEC-20261218-a9e431 Vibez file bytes are immutable objects on the operator's volume

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit f2c11cb29).

**When** 2026-10-03

**What** File bytes (uploads, avatars, room images, emoji, previews, icon) live as flat objects named by 64 hex digits in `VIBEZ_OBJECTS_DIR`, written to a temporary name, fsynced, renamed and the directory fsynced; SQL references only finalized objects, and a collector removes objects older than an hour that nothing references.

**Why** PostgreSQL stays small and backups split cleanly, and a crash can leave at most an unreferenced object, never a row pointing at a partial file.

**Where** `apps/server/src/objects.rs#LocalObjects` `apps/server/src/room_avatars.rs#image`

**Tests** `apps/server/tests/files.rs` (corrupt_interrupted_and_cancelled_uploads_never_publish_a_message)

**Evidence** Commit f2c11cb29 (objects.rs, with protected avatars). brain/architecture/server.md, section Data.

**Revisit** If an object store (S3) is supported, or several server processes need shared storage.
