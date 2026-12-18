# DEC-20261218-6fa4a5 Room notes are saved whole and refused in encrypted rooms

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent with the Notes tab (2026-11-02).

**When** 2026-11-02

**What** A room's notes are one markdown document saved whole against the revision it was read at; a stale save answers 409 `revision_conflict` and the apps keep the draft; an encrypted Vibez room refuses notes (409 `notes_encrypted_room`); saving publishes the room rather than adding a wire event.

**Why** Live co-editing (operational transforms, CRDTs) is out of proportion for notes edited now and then, and a whole-document save is what both Slack canvases and the server can offer. Notes stored in clear would leak what an encrypted room hides. Publishing the room keeps older clients decoding the journal.

**Where** `apps/server/src/notes.rs` `apps/server/migrations/0066_room_notes.sql` `apps/desktop/crates/rv-core/src/notes.rs` `apps/mobile/lib/noteMerge.ts#mergeNotes`

**Tests** `apps/server/tests/notes.rs` `apps/mobile/lib/noteMerge.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Room notes are saved whole and refused in encrypted rooms (2026-11-02)'. Commit b8d1ab72e. Encrypting notes under the room's MLS group is recorded debt.

**Revisit** When notes can be encrypted under the room's MLS group, or concurrent editing becomes common.
