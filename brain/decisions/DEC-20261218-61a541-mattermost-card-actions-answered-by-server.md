# DEC-20261218-61a541 Mattermost card actions are answered by the server

**Kind** Rule

**Status** active

**Who** Unknown who chose. Implemented in 43ada409a and 2f179c34f.

**When** 2026-10-17

**What** For Mattermost and kChat interactive cards the server says what a press answers and where a private post goes: a menu choice travels as `selected_option` beside the cookie, as Mattermost's webapp sends it; people and channel menus search the server rather than the room list; the chosen value shows only on the current screen until the integration updates its post; ephemeral posts are shown but never stored.

**Why** The same rule as post rendering: follow the server's data rather than invent. An integration answers by updating the post when it keeps one, and an ephemeral post belongs to the moment it was sent.

**Where** `apps/mobile/providers/mattermost/actions.ts#MmActions`, `apps/mobile/providers/mattermost/translator.ts#ephemeralNote`, `apps/desktop/crates/rv-core/src/mattermost/sync.rs#action_body`, `apps/desktop/crates/rv-core/src/mattermost/sync.rs#ephemeral`, `apps/desktop/crates/rv-core/src/mattermost/translate.rs`, `apps/mobile/app/card-menu.tsx`, `apps/mobile/ui/cardActions.ts`, `apps/mobile/ui/cardMenuStore.ts`, `apps/mobile/ui/integrationCard.tsx` `apps/mobile/lib/integrationCards.ts#cardActionRoute` `apps/desktop/macos/Sources/RocketVibeKit/CardMenus.swift`

**Tests** `apps/desktop/crates/rv-core/src/mattermost/sync.rs` (a_menu_choice_travels_as_the_selected_option_beside_the_cookie, an_ephemeral_update_is_never_stored), `apps/mobile/providers/mattermost/translator.test.ts`; `apps/mobile/ui/cardMenuStore.test.ts` `apps/mobile/lib/integrationCards.test.ts`; `apps/desktop/macos/Tests/RocketVibeKitTests/CardMenuTests.swift`

**Evidence** Moved from brain/decisions.md, section 'Mattermost posts read as the official apps show them (2026-10-17)'. Commits 43ada409a (card buttons, ephemeral updates) and 2f179c34f (card menus).

**Revisit** When Mattermost's interactive message protocol changes, or the apps start keeping a post's menu choice across screens.
