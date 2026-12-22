# DEC-20261218-47bb24 A quote's excerpt belongs to the reader's authorization

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 8563f221e).

**When** 2026-10-02

**What** A message stores only references to the messages it quotes; the excerpt is computed for each reader at read time from what that reader may see, and quoting a file keeps the source room's authority without creating any grant in the destination room.

**Why** Copying the quoted text into the quoting message would leak it to members of another room and keep it after the original is edited or deleted.

**Where** `apps/server/src/quotes.rs#valid_references` `apps/server/src/quotes.rs#personalize`

**Tests** `apps/server/tests/files.rs` (quoted_files_keep_the_source_room_authority_and_never_create_destination_grants) `apps/server/src/quotes.rs` (inline tests)

**Evidence** Commit 8563f221e. docs/protocol/QUOTES.md.

**Revisit** If quotes must survive the deletion of their source.
