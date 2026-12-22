# DEC-20261218-487c77 Room and profile text render as bounded, safe Markdown nodes

**Kind** Rule

**Status** active

**Who** unknown, implemented in 849c2f831 and 642af0c70.

**When** 2026-10-12

**What** Room topics, descriptions, profile text and link titles become a bounded list of Markdown nodes rendered by the existing React message renderer, never HTML; a link opens only through `safeLink` (http, https or mailto), a linked card title no longer nests a link inside a link, and system texts and previews name people as the controller resolves them.

**Why** These texts come from other users and the server: rendering them as nodes with checked links keeps script and odd schemes out.

**Where** `apps/web/src/markdown-text.ts#inlineText` `apps/web/src/markdown-text.ts#linkedTitle` `apps/web/src/ui/links.ts#safeLink` `apps/web/src/presentation.ts#previewText`

**Tests** `apps/web/tests/markdown-text.test.ts` `apps/web/tests/presentation.test.ts`

**Evidence** 849c2f831 (2026-10-12) added `markdown-text.ts`; 642af0c70 (2026-10-17, 'a linked card title no longer nests links'); be807072f (2026-10-09) added the presentation tests.

**Revisit** If room texts start carrying the server's parsed tree like messages do.
