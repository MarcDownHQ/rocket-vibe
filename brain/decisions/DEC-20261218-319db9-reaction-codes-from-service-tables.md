# DEC-20261218-319db9 Reaction codes come from each service's own table

**Kind** Rule

**Status** active

**Who** unknown, implemented per provider: Vibez aliases in b690a4191, Rocket.Chat in 4479fb174, Slack in 00b8e52a4, Mattermost and Teams in 7c8541e51 and f4608eb73; who chose the approach is not recorded.

**When** 2026-10-01

**What** Reactions are kept and shown as the apps' shortcodes (skin tones as `<name>_tone<1-5>`) and translated in each driver to that service's own codes, from frozen tables generated from the service's reference data, names only and never artwork: Rocket.Chat from its 8.5 `emoji.list` (`scripts/rocketchat-emojis.json`, a glyph sent as an accepted alias or hidden when it has none), Vibez canonical emoji-toolkit names with aliases folded by `scripts/generate-native-emojis.mjs` from the desktop table (the server canonicalises through `emojis::canonical` too); a name that is already canonical is stored with an empty value, so no table pairs a code with itself (a pair like `flag_pw` to `flag_pw` reads as a password assignment to secret scanners), and the web client derives canonical names from the emoji table it already loads, Mattermost tones as `<name>_<tone>_skin_tone`, Slack from iamcal's emoji-datasource, Teams from Microsoft's Teams reactions reference; each generator writes the table every app reads.

**Why** Services name the same glyph differently and refuse codes they do not know (`chat.react` answers "Invalid emoji provided" for newer Unicode emoji, Teams reacts by id), so guessing from Unicode names fails at send time; translating at the boundary keeps one reaction model for the screens, an alias and its canonical name count as one reaction on every client, generating one table per service from the upstream source keeps the apps and the server identical, and taking names only avoids the artwork licences.

**Where** `scripts/rocketchat-emojis.json` `scripts/generate-native-emojis.mjs` `scripts/generate-slack-emojis.mjs` `scripts/generate-teams-emoticons.mjs` `crates/rv-protocol/src/emojis.rs#canonical` `crates/rv-protocol/data/emoji-aliases.json` `crates/rv-slack/data/slack-emojis.tsv` `packages/provider-slack/src/emojis.generated.ts` `crates/rv-teams/data/teams-emoticons.tsv` `packages/provider-teams/src/emoticons.generated.ts` `apps/mobile/lib/emojis.rocketchat.generated.ts` `apps/desktop/scripts/generate-emojis.mjs` `crates/rv-provider/data/emojis.tsv` `apps/mobile/lib/rocketchatReactions.ts#rocketChatReaction` `apps/mobile/providers/mattermost/reactions.ts#reactionCode` `apps/mobile/providers/mattermost/reactions.ts#reactionName` `apps/mobile/providers/vibez/emojis.ts#canonicalEmoji` `apps/mobile/providers/vibez/emoji-aliases.generated.ts` `crates/rv-slack/src/emojis.rs` `packages/provider-slack/src/emojis.ts#reactionCode` `packages/provider-slack/src/emojis.ts#slackName`

**Tests** `apps/mobile/lib/rocketchatReactions.test.ts`; `apps/mobile/providers/mattermost/reactions.test.ts`; `apps/server/scripts/check.sh` runs the Vibez alias generator in check mode (fails when the generated file is stale); `apps/desktop/macos/Tests/RocketVibeKitTests/SettingsTests.swift` (reaction codes); `crates/rv-slack/src/emojis.rs`; `packages/provider-slack/src/emojis.test.ts`

**Evidence** 4479fb174 (2026-10-08) records the Rocket.Chat probe ("chat.react refuses any other code"), also listed in brain/architecture/rocket-chat-facts.md; b690a4191 (2026-10-01, durable reactions on Vibez, aliases from emoji-toolkit, MIT), 00b8e52a4 (2026-10-14), 7c8541e51 (2026-10-31, Mattermost and Teams reactions show their emoji) and f4608eb73 (2026-10-31) add the other tables; brain/architecture/shared-crates.md, rv-protocol. The Slack and Teams generators have no drift check and the mobile Vibez alias table has no dedicated test.

**Revisit** When the target Rocket.Chat server moves past 8.5 (regenerate its table), the emoji table is upgraded to a newer Unicode set, a server adopts Unicode reactions, or a service publishes a machine-readable reaction list to fetch instead.
