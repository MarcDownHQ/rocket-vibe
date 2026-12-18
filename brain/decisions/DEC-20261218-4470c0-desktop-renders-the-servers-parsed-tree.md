# DEC-20261218-4470c0 The desktop renders a message from the server's parsed tree through one block renderer

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agent in a4309f3c0, 9aff6db16, 8ba20cdcb and d278c3e0f.

**When** 2026-09-24

**What** rv-core turns a Rocket.Chat message's `md` tree (the server's @rocket.chat/message-parser output) into blocks of Pango markup, falling back to plain text when `md` is absent and showing an unknown node's text rather than dropping it; quotes, files, cards and link previews become typed attachments; a Vibez message's native document, integration cards and private link preview manifests are translated into those same blocks and attachments, and SwiftUI and the GTK emoji views read the same markup as styled runs; the shared fixtures in `docs/protocol/` are the contract every app is checked against.

**Why** Parsing message markup again on the client would disagree with the server and with the other apps; one renderer per app fed by every provider keeps a message looking the same whatever server it came from, and a shared corpus catches a drift between apps.

**Where** `apps/desktop/crates/rv-core/src/markdown.rs#text_of` `apps/desktop/crates/rv-core/src/runs.rs#runs` `apps/desktop/crates/rv-core/src/content.rs#QUOTE_DEPTH` `apps/desktop/crates/rv-core/src/native/markdown.rs#tree` `apps/desktop/crates/rv-core/src/native/cards.rs` `apps/desktop/crates/rv-core/src/native/link_previews.rs#from_entry` `apps/desktop/crates/rv-core/src/native/store/link_previews.rs#preview_scope` `apps/desktop/crates/rv-core/examples/export-native-rendering.rs`

**Tests** `apps/desktop/crates/rv-core/tests/rendering_corpus.rs` `apps/desktop/crates/rv-core/tests/native_cards.rs` `apps/desktop/crates/rv-core/tests/native_link_previews.rs`

**Evidence** a4309f3c0 (keep the server's markdown tree, 2026-09-24), 9aff6db16 (quotes, files, previews), 8ba20cdcb (styled runs for rv-ffi, 2026-09-29), 4da5cbea8 (shared parity corpus, 2026-10-01), d278c3e0f (native documents and the rendering fixture export, 2026-10-02), 6c85995d6 and 1e073b128 (native cards and previews, 2026-10-03). Who chose the server tree over a client parser is not recorded; Mattermost's own rendering rule is a separate record.

**Revisit** When Rocket.Chat stops sending `md`, or a provider sends a tree the corpus does not cover, extend the corpus first.
