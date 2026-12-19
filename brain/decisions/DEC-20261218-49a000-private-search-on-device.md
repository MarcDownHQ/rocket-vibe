# DEC-20261218-49a000 Private search runs on the device without an index

**Kind** Rule

**Status** active

**Who** unknown, recorded in 2b0657a24.

**When** 2026-10-05

**What** Search in encrypted rooms walks the verified journal, then the recovered history, with amendments applied, decrypting documents on each search; no plaintext index is kept.

**Why** The server holds only ciphertext, and a persistent plaintext index would be a second copy of private text outside the protected archive.

**Where** `apps/desktop/crates/rv-core/src/native/crypto/enrollment/rooms/messages.rs#search`.

**Tests** `apps/desktop/crates/rv-core/tests/native_crypto/rooms.rs`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Recorded in 2b0657a24 (2026-10-05).

**Revisit** If search over large encrypted histories becomes too slow.
