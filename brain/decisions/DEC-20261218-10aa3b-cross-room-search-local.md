# DEC-20261218-10aa3b Search across rooms reads the local store

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agent in 36895e703 (GTK), a453f0f05 (SwiftUI), 053bacb8d (mobile) and fa178a91a (web).

**When** 2026-10-10

**What** Searching messages across all rooms of an account matches the words of every message the device already holds (the desktop store through `Session::search_local`, mobile SQLite, the web browser's model with encrypted conversations searched inside each one), newest first and grouped under each room's name, as the user types, and opening a hit opens its message in its room; no server search is called for it, while finding people and channels (spotlight) and searching the open room still ask the server, the latter's results kept ephemeral.

**Why** Rocket.Chat's `chat.search` takes one room at a time, and asking every room would spend the REST rate limit of 10 calls a minute; the Vibez server holds no plaintext index for private rooms; the device already keeps the messages the user is likely to look for, and old isolated results have no place in the local window.

**Where** `apps/desktop/crates/rv-gtk/src/local_search.rs` `apps/desktop/crates/rv-ffi/src/rocket_chat.rs` `apps/desktop/macos/Sources/RocketVibe/LocalSearch.swift` `apps/mobile/app/search.tsx` `apps/mobile/app/message-search.tsx` `apps/mobile/app/search-messages.tsx` `apps/mobile/ui/localSearch.ts` `apps/web/src/local-search.ts#searchLocal` `apps/web/src/local-search.ts#LOCAL_SEARCH_LIMIT` `apps/web/src/panels.ts#localSearch`

**Tests** `apps/desktop/crates/rv-gtk/src/smoke/rocket_chat.rs` (the local_search smoke step, the desktop's only test) `apps/mobile/db/upserts.test.ts` `apps/mobile/providers/vibez/search.test.ts` `apps/web/tests/local-search.test.ts` `apps/web/tests/global-search.mjs`

**Evidence** Header comment of `local_search.rs`; commits d984b411b and 08919282f (2026-07-10, spotlight and room search), 36895e703 (GTK) and a453f0f05 (SwiftUI) and 053bacb8d (mobile), 2026-10-10, fa178a91a (web, 2026-10-11); brain/features/search.md.

**Revisit** If Rocket.Chat or the Vibez server offers a cross-room search route the apps can use, or if the store stops keeping every message it saw.
