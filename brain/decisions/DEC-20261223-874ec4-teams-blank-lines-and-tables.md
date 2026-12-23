# DEC-20261223-874ec4 Typed blank lines and tables leave as Teams' own HTML

**Kind** Rule

**Status** active

**Who** The maintainer reported both renderings (2026-12-23); an agent chose the HTML.

**When** 2026-12-23

**What** A blank line between two paragraphs leaves as `<p>&nbsp;</p>`; blank lines around a list, quote, heading, code block or table are dropped. A markdown table leaves as a `<table itemprop="copy-paste-table">` of `<td><p>` cells. Received headings, quotes and lists keep to lines of their own, and one blank paragraph comes back as one blank line. The Rust and TypeScript converters behave alike.

**Why** Teams renders no markdown: a table arrived as raw `| … |` text, and consecutive `<p>` have no gap. Teams already spaces the other blocks, so a kept blank line there showed as an extra gap.

**Where** `crates/rv-teams/src/service.rs#to_html` `crates/rv-teams/src/translate.rs#convert` `packages/provider-teams/src/outbox.ts#toHtml` `packages/provider-teams/src/translate.ts`

**Tests** `crates/rv-teams/src/service.rs` `crates/rv-teams/src/translate.rs` `packages/provider-teams/src/translate.test.ts`

**Evidence** Probed 2026-12-23: Teams accepts and stores both forms of table and the blank paragraph. Posts written in Teams carry blank paragraphs between paragraphs and none before a list.

**Revisit** If Teams changes how its composer writes blank lines or tables.
