# DEC-20261223-874ec4 Typed blank lines and tables leave as Teams' own HTML

**Kind** Rule

**Status** active

**Who** The maintainer reported both renderings (2026-12-23); an agent chose the HTML.

**When** 2026-12-23

**What** A blank line between two paragraphs leaves as `<p>&nbsp;</p>`; blank lines around a list, quote, heading, code block or table are dropped. A markdown table leaves as a `<table itemprop="copy-paste-table">` of `<td><p>` cells. Received headings, quotes and lists keep to lines of their own, and one blank paragraph comes back as one blank line. Emphasis hugs its words, and words that only look like markdown are kept as words. Copying a message gives those words, without the escapes and with people by name. The Rust and TypeScript converters behave alike, over one corpus.

**Why** Teams renders no markdown: a table arrived as raw `| … |` text, and consecutive `<p>` have no gap. Teams already spaces the other blocks, so a kept blank line there showed as an extra gap.

**Where** `crates/rv-teams/src/compose.rs#to_html` `crates/rv-teams/src/translate.rs#convert` `packages/provider-teams/src/compose.ts#toHtml` `crates/rv-teams/src/marks.rs` `packages/provider-teams/src/marks.ts` `crates/rv-teams/src/entities.rs` `packages/provider-teams/src/entities.ts` `apps/desktop/crates/rv-core/src/parse.rs` `apps/desktop/crates/rv-core/src/session.rs#copy_text` `apps/desktop/crates/rv-ffi/src/people.rs#copy_text` `apps/desktop/crates/rv-gtk/src/actions_menu.rs` `apps/desktop/macos/Sources/RocketVibe/RoomView.swift` `apps/desktop/macos/Sources/RocketVibeKit/RoomModel.swift#copiedText` `apps/mobile/app/message-actions.tsx#copiedText` `packages/provider-teams/src/translate.ts`

**Tests** `crates/rv-teams/tests/html.json` `crates/rv-teams/tests/html.rs` `packages/provider-teams/src/html.test.ts` `packages/provider-teams/src/compose.test.ts` `crates/rv-teams/src/compose.rs` `crates/rv-teams/src/translate.rs` `packages/provider-teams/src/translate.test.ts`

**Evidence** Probed 2026-12-23: Teams accepts and stores both forms of table and the blank paragraph. Posts written in Teams carry blank paragraphs between paragraphs and none before a list.

**Revisit** If Teams changes how its composer writes blank lines or tables.
