# DEC-20261224-1930f0 Tables parsed by Rocket.Chat draw as our own

**Kind** Rule

**Status** active

**Who** The maintainer reported a table message showing only its last cell (2026-12-24). The implementing agent chose the fix.

**When** 2026-12-24

**What** The renderers read two table shapes: message-parser's (`value: {header, rows}`, cells wrapped in `TABLE_CELL` with their alignment) and the one our local parsers build. Both draw the same grid, every row cut or padded to the header's width. The server's tree is not parsed again or repaired: a last row written without its closing pipe keeps the empty cell and the stray paragraph the server made of it.

**Why** Both shapes carry the type `TABLE`, so the server's was taken for ours and drew an empty grid. Our own shape stays readable because Mattermost messages are stored with it in `md`.

**Where** `apps/desktop/crates/rv-core/src/markdown.rs#unwrapped` `apps/mobile/lib/markdown.ts#serverTable`

**Tests** `apps/desktop/crates/rv-core/src/markdown.rs` `apps/mobile/lib/markdown.test.ts`

**Evidence** The stored `md` of the reported message (Rocket.Chat 8.9) and the output of message-parser 0.33.1, 2026-12-24. The type is absent from 0.31.36 and present in 0.32.0.

**Revisit** When mobile bundles message-parser 0.32 or later, its local parser can build the server's shape itself.
