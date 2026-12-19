# DEC-20261218-ec3a74 Social content rides an additive Message.social field

**Kind** ADR

**Status** active

**Who** Not recorded; implemented in f57678188.

**When** 2026-10-11

**What** Polls, game nights and public image posts travel in an optional `Message.social` field with readable text fallbacks and capability-gated controls; GIPHY credentials stay on the server; Rocket.Chat clients use the installed app's preview REST contract; encrypted rooms refuse structured social content.

**Why** IntegrationCard forbids unknown fields, so extending it would make older clients reject these messages; the encrypted protocol does not carry social content yet.

**Where** `crates/rv-protocol/src/lib.rs#Message.social` `crates/rv-protocol/src/social.rs#SocialCard` `apps/server/src/social.rs#plain_room` `apps/server/src/giphy.rs#Giphy` `apps/desktop/crates/rv-core/src/social.rs#previews` `apps/desktop/crates/rv-ffi/src/social.rs` `apps/desktop/crates/rv-gtk/src/social.rs` `apps/desktop/crates/rv-core/src/native/social.rs` `apps/web/src/social.tsx#SocialMessage` `apps/web/src/social-parity.css` `apps/mobile/app/social.tsx` `apps/mobile/ui/social.tsx` `apps/mobile/ui/gifSelection.ts` `apps/mobile/lib/giphy.ts#sendGiphy` `apps/desktop/macos/Sources/RocketVibe/Social.swift` `apps/desktop/macos/Sources/RocketVibeKit/SocialModel.swift`

**Tests** `apps/server/tests/social.rs` (polls, game nights, configured_giphy_is_advertised_without_exposing_the_key) `apps/web/tests/social.mjs` `apps/desktop/crates/rv-gtk/src/smoke/giphy.rs` `apps/mobile/providers/vibez/social.test.ts` `apps/mobile/providers/vibez/socialImages.test.ts`; `apps/mobile/ui/gifSelection.test.ts` `apps/mobile/lib/giphy.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Typed social content (2026-10-11)'. f57678188 (2026-10-11).

**Revisit** When the encrypted protocol can carry structured social content.

**Alternatives** Extending IntegrationCard; plain-text messages only.

**Consequences** Older clients show the text fallback; encrypted rooms have no polls or game nights.
