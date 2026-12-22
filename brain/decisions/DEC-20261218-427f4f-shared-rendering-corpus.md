# DEC-20261218-427f4f One message rendering corpus every app must pass

**Kind** Rule

**Status** active

**Who** unknown, implemented in 4da5cbea8 and d278c3e0f.

**When** 2026-10-01

**What** Message formatting is pinned by two shared corpora in `docs/protocol/`: `rendering.fixture.json` (source text, expected node kinds and visible text, for the Rocket.Chat-style parsers) and `native-rendering.fixture.json` (source text and the exact Vibez `native1` document produced by `rv_protocol::markdown`); the mobile, GTK core, FFI and protocol test suites each read the same files.

**Why** Parity between the four apps is a project rule; one corpus that every renderer is tested against makes a formatting difference a failing test instead of a visual drift noticed late, and exporting the native corpus from the Rust parser keeps the expected documents from being hand-edited.

**Where** `docs/protocol/rendering.fixture.json` `docs/protocol/native-rendering.fixture.json` `crates/rv-protocol/src/bin/export-rendering-fixture.rs`

**Tests** `apps/mobile/lib/renderingCorpus.test.ts` `apps/desktop/crates/rv-core/tests/rendering_corpus.rs` `apps/desktop/crates/rv-ffi/tests/rendering_corpus.rs` `crates/rv-protocol/tests/native_rendering.rs` `apps/mobile/providers/vibez/markdown.test.ts`

**Evidence** 4da5cbea8 (2026-10-01, "define parity contracts and shared rendering corpus") added `rendering.fixture.json`; d278c3e0f (2026-10-02) added the native corpus. Who chose a shared corpus is not recorded.

**Revisit** When a new formatting construct ships (add its case first), or if the web client grows its own parser outside these suites.
