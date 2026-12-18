# DEC-20261218-b9b41f The composer writes Rocket.Chat's markup by one set of rules in every app

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agent in e504a24e5 and 886732e29 (desktop) and ae9c3354b and 3b2c9a671 (mobile); who asked is not recorded.

**When** 2026-09-24

**What** Draft formatting (bold, italic, strike, code, fences, quotes, headings, lists, links) is edited as Rocket.Chat's own markup (`*bold*`, `_italic_`, `~strike~`) by toolbar operations decided in rv-core (`toggle_wrap`, `toggle_lines`, `code_block`, `link`, `list_break`), together with what the cursor is typing (`@mention`, `:emoji`) and what to offer for it, so GTK and SwiftUI share one behaviour; the mobile formatting buttons and list continuation reproduce those rules case for case, counting positions in UTF-16 units as `TextInput` does.

**Why** The server parses the markup the official clients write, so a draft must carry that markup and nothing richer, and it must format the same way in every app; keeping the editing rules in the UI-free core, mirrored by mobile, avoids each toolkit implementing them differently.

**Where** `apps/desktop/crates/rv-core/src/compose.rs#toggle_wrap` `apps/desktop/crates/rv-core/src/compose.rs#toggle_lines` `apps/desktop/crates/rv-core/src/completion.rs#query` `apps/mobile/lib/formatting.ts#toggleWrap` `apps/mobile/lib/formatting.ts#toggleLines` `apps/mobile/lib/listBreak.ts#listBreak`

**Tests** `apps/desktop/crates/rv-core/src/compose.rs` `apps/desktop/crates/rv-core/src/completion.rs` (inline unit tests, run by `.github/workflows/desktop.yml`) `apps/mobile/lib/formatting.test.ts` `apps/mobile/lib/listBreak.test.ts`

**Evidence** e504a24e5 (completion, 2026-09-24), 886732e29 (draft formatting rules in rv-core, 2026-09-29), ae9c3354b and 3b2c9a671 (mobile formatting and list continuation, 2026-10-10). The desktop has no dedicated test file outside the inline tests.

**Revisit** When a provider's markup differs from Rocket.Chat's (Slack, Teams), translate at send time rather than teach the toolbar a second dialect; revisit mobile whenever the rules in compose.rs change.
