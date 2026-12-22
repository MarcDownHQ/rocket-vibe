# DEC-20261218-5700f7 X post cards ask X only on Rocket.Chat accounts

**Kind** ADR

**Status** superseded

**Who** The maintainer chose (2026-10-14) to have the apps ask X themselves on Rocket.Chat accounts, through X's own endpoint. Implemented in c8a74cd1b.

**When** 2026-10-14

**What** X post cards are filled from what the chat server unfurled (OpenGraph), nothing scraped on the device. Only where the server cannot unfurl X, Rocket.Chat accounts, does a card with no text ask X's syndication endpoint (the one X's own embed widget reads, never a third-party mirror), and never for an encrypted message. Mobile asks only for rocketchat clients; desktop's applies() asks on every account that is not Vibez, Mattermost/kChat, Teams or WhatsApp, so a Slack account asks there too.

**Why** Reading a room should tell no one but the chat server which posts were linked. X serves its tags to ordinary agents, so Vibez and Mattermost need nothing more, but Rocket.Chat 8.5 fetches X with a Googlebot agent that X refuses, leaving its cards empty. The maintainer accepted that the device then tells X which posts it shows, and preferred X itself to fxtwitter-like mirrors.

**Alternatives** Leave Rocket.Chat's X cards empty; use a third-party mirror (fxtwitter and the like); ask X on every provider.

**Consequences** On Rocket.Chat accounts the device contacts X for each linked post without text; a change to X's syndication token or answer breaks those cards; Vibez, Mattermost, kChat and WhatsApp never ask.

**Where** `apps/mobile/lib/xSyndication.ts#fetchXPost`, `apps/mobile/ui/xPostCard.tsx#useXPost`, `apps/desktop/crates/rv-core/src/x_syndication.rs#applies`, `apps/desktop/crates/rv-core/src/x_syndication.rs#ENDPOINT`, `apps/desktop/crates/rv-gtk/src/rows.rs`, `apps/desktop/crates/rv-ffi/src/links.rs`, `apps/web/src/x-links.ts#xPostLink` `apps/mobile/lib/xPosts.ts#detectXPosts` `apps/mobile/lib/linkPreview.ts#linkPreviews`

**Tests** `apps/mobile/lib/xSyndication.test.ts`, `apps/mobile/lib/linkPreview.test.ts`, `apps/desktop/crates/rv-core/src/x_syndication.rs` (unit tests), `apps/web/tests/x-links.test.ts` `apps/mobile/lib/xPosts.test.ts`

**Evidence** Moved from brain/decisions.md, section 'X posts: server metadata, and X itself on Rocket.Chat only (2026-10-14)'. Rocket.Chat's refusal probed on 8.5.1 on 2026-10-14 (brain/architecture/rocket-chat-facts.md). Commit c8a74cd1b. That desktop also asks on Slack accounts was read in the code on 2026-12-19; no decision covers it.

**Revisit** When Rocket.Chat unfurls X itself, when X closes or changes the syndication endpoint, or when the desktop's Slack case is settled.
