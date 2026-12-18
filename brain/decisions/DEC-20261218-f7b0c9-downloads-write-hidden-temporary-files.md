# DEC-20261218-f7b0c9 Downloads write to their own hidden temporary file

**Kind** Rule

**Status** active

**Who** The maintainer decided, from the 2026-11 review.

**When** 2026-11-30

**What** Desktop downloads, exports, updates and the WhatsApp engine write to `.<file name>.<random>.part` beside the destination, created with `create_new`, renamed on success and removed on failure; the engine downloads one message's attachment once at a time (`actions::Turns`), a second request waiting and finding the file.

**Why** `<dest>.part` with truncate let two downloads of one file, or of files sharing a stem, write into each other.

**Where** `apps/desktop/crates/rv-core/src/partial.rs#sibling` `crates/rv-whatsapp/engine/src/actions.rs#Turns` `apps/mobile/lib/streamingFile.ts#copyVerifiedFile`

**Tests** `apps/desktop/crates/rv-core/src/partial.rs` `apps/mobile/lib/streamingFile.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Downloads write to their own hidden temporary file (2026-11-30)'. The sibling helper's history starts at commit 446a139ac; the per-transfer random name dates from the 2026-11-30 heading.

**Revisit** If a platform cannot rename atomically within the destination directory.
