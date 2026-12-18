# DEC-20261218-0e5d0f The web composer edits text with GTK's draft spans, not a rich-text editor

**Kind** Rule

**Status** active

**Who** unknown, implemented in 6eda44807 and 849c2f831 by the implementing agent.

**When** 2026-10-08

**What** The composer is a contenteditable text editor that keeps the draft as plain Markdown and styles it with the GTK draft spans (bold, italic, strike, inline and fenced code, headings, quotes, muted markers hidden away from the cursor line), preserving the text and UTF-16 selection across restyling; it handles line breaks, plain-text paste, IME composition, undo and redo; room and thread composers share the format toolbar and shortcuts; emoji completion shows Unicode glyphs or protected custom images but inserts and sends the plain `:shortcode:`.

**Why** What is sent is the Markdown the user sees, as in GTK, and no rich-text library or HTML ever reaches a message.

**Where** `apps/web/src/composer.ts#draftSpans` `apps/web/src/composition.ts#listBreak` `apps/web/src/ui/format.tsx#ComposerFormatBar` `apps/web/src/emoji.ts#canonical`

**Tests** `apps/web/tests/composer.mjs` `apps/web/tests/composition.test.ts` `apps/web/tests/emoji-completion.mjs`

**Evidence** 6eda44807 (2026-10-08); 849c2f831 (2026-10-12) shared format toolbar; 376da30b6 (2026-10-12) emoji completion; brain/architecture/web-client.md, 'Delivery and design'.

**Revisit** If the browser's EditContext API makes a native-input editor simpler, or the GTK draft spans change.
