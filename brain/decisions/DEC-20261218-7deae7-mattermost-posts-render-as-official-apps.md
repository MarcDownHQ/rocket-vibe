# DEC-20261218-7deae7 Mattermost posts render as the official apps show them

**Kind** Rule

**Status** active

**Who** Unknown who chose; prompted by kChat's own client rendering posts better than ours. Implemented in b594362dc and 72962a645.

**When** 2026-10-17

**What** Mattermost and kChat posts follow the server's data as the official apps do: shortcodes and markdown links render instead of raw text, a reminder's text is rebuilt from its props in the app's language, linked posts (permalink previews) sit under the text where Mattermost puts them while Rocket.Chat quotes stay above, and GFM pipe tables are parsed locally.

**Why** Our apps showed raw :shortcode:, `[label](url)`, the hook creator's name and an English sentence where kChat's client showed Euria access requests, webhook posts, reminders and linked posts properly. The server words a reminder in its own language; a quote is read before what answers it; message-parser does not know pipe tables and integrations post them.

**Where** `apps/mobile/providers/mattermost/translator.ts#reminderOf`, `apps/desktop/crates/rv-core/src/mattermost/translate.rs#reminder`, `apps/mobile/lib/markdown.ts#splitTables`, `apps/desktop/crates/rv-core/src/parse.rs#table_cells`, `apps/mobile/ui/messageRow.tsx` `apps/mobile/lib/reminder.ts#localizedReminder`

**Tests** `apps/mobile/providers/mattermost/translator.test.ts`, `apps/mobile/lib/markdown.test.ts`, `apps/desktop/crates/rv-core/src/mattermost/translate.rs` (unit tests), `apps/desktop/crates/rv-core/src/parse.rs` (unit tests) `apps/mobile/lib/reminder.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Mattermost posts read as the official apps show them (2026-10-17)'. Commits b594362dc (desktop) and 72962a645 (mobile, splitTables).

**Revisit** When message-parser learns pipe tables, or Mattermost moves its permalink previews.
