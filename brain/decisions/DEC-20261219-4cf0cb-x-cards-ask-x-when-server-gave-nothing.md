# DEC-20261219-4cf0cb X post cards ask X wherever the server left them empty

**Kind** ADR

**Status** active

**Supersedes** DEC-20261218-5700f7

**Who** The maintainer reported on 2026-12-19 that an X link showed no post inline, only the handle and "Open the post on X". An agent proposed extending the fallback to every account but Vibez and WhatsApp; the maintainer chose that option on 2026-12-19 over Teams alone or Rocket.Chat only.

**When** 2026-12-19

**What** X post cards are filled from what the chat server unfurled (OpenGraph) first. A card the server left without text asks X's syndication endpoint (the one X's own embed widget reads), then X's oEmbed endpoint when syndication refuses (never a third-party mirror) on every account except Vibez, whose server fetches X with an agent X serves, and WhatsApp, whose messages are end-to-end encrypted; never for an encrypted message on any account. Mobile asks for every client kind but `vibez` and `whatsapp`; desktop's applies() asks on every account but Vibez and WhatsApp.

**Why** Teams has no server-side unfurl (the Teams client builds previews itself), so a link sent from anything but the Teams web client reached our apps with nothing, as on Rocket.Chat; Mattermost and kChat unfurls can come back empty too. The card only asks when the server gave no text, so a server that described the post still decides what it shows. The device then tells X which posts it shows in those rooms, as the 2026-10-14 decision already accepted for Rocket.Chat.

**Alternatives** Keep the fallback on Rocket.Chat and Slack only and leave Teams, Mattermost and kChat cards empty; add Teams alone; use a third-party mirror (fxtwitter and the like).

**Consequences** While syndication refuses, every card read from X has its text but no picture or author photo. Teams, Mattermost and kChat accounts contact X for each linked post the server left without text; Vibez and WhatsApp never ask; a change to X's syndication token or answer empties those cards on more accounts.

**Where** `apps/mobile/lib/xSyndication.ts#fetchXPost`, `apps/mobile/lib/xSyndication.ts#parseOEmbed`, `apps/mobile/ui/xPostCard.tsx#useXPost`, `apps/mobile/ui/xPostCard.tsx#XPosts`, `apps/desktop/crates/rv-core/src/x_syndication.rs#applies`, `apps/desktop/crates/rv-core/src/x_syndication.rs#ENDPOINT`, `apps/desktop/crates/rv-core/src/x_syndication.rs#OEMBED`, `apps/desktop/crates/rv-core/src/x_syndication.rs#parse_oembed`, `apps/desktop/crates/rv-gtk/src/rows.rs`, `apps/desktop/crates/rv-ffi/src/links.rs`, `apps/web/src/x-links.ts#xPostLink` `apps/mobile/lib/xPosts.ts#detectXPosts` `apps/mobile/lib/linkPreview.ts#linkPreviews`

**Tests** `apps/mobile/lib/xSyndication.test.ts`, `apps/mobile/lib/linkPreview.test.ts`, `apps/desktop/crates/rv-core/src/x_syndication.rs` (unit tests), `apps/web/tests/x-links.test.ts` `apps/mobile/lib/xPosts.test.ts`

**Evidence** Maintainer's screenshot of 2026-12-19 (an empty X card). On 2026-12-19 the syndication endpoint answered 403 to every request tried while publish.x.com/oembed answered the same posts (brain/features/x-posts.md); rv-core's live test passes through oEmbed. Teams leaving X out came from 12f0cc8b9, a bulk change that kept Rocket.Chat-only features (GIFs, stickers, encryption settings, server icon) off Teams accounts, with no reason given for X. DEC-20261218-5700f7 for the original rule and its Rocket.Chat probe.

**Revisit** When X closes or changes the syndication endpoint, or when Teams starts attaching X previews to messages.
