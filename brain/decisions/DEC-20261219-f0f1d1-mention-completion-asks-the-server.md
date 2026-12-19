# DEC-20261219-f0f1d1 Mention completion asks the server once typing pauses

**Kind** Rule

**Status** active

**Supersedes** DEC-20261218-ee2372

**Who** The maintainer asked for it (a Teams colleague who never wrote in the chat could not be mentioned, 2026-12-19, and suspected long member lists); the implementing agent chose the delays, the per-provider calls and the order.

**When** 2026-12-19

**What** `@` completion shows the room's recent authors at once from the local database, then, after a pause in typing (300 ms on Android, GTK and SwiftUI, 250 ms on the web), asks the server for the prefix and merges what it finds after them, without duplicates, matching case and accents aside on the username and each word of the display name: Rocket.Chat `rooms.membersOrderedByRole?filter=` in a channel or group, else `spotlight` users; Mattermost and kChat `users/autocomplete?in_channel=&name=`; Slack the people directory; Teams the room's roster (cached five minutes) then the tenant's people search; Vibez `GET /api/v1/users?q=`, which filters on the server (username prefix or display-name substring, 20 at most; without `q` the list stays the first 100 usernames). Each provider lists its whole-room mentions (`all`/`here`; `channel`/`all`/`here`; `channel`/`here`; Teams `Everyone`, offered first). Emoji completion stays local only. A stale answer is dropped.

**Why** Recent authors alone miss every member who has not written lately, and the web's first-hundred user list missed everyone after it; one debounced request per pause stays far under the servers' rate limits.

**Where** `apps/desktop/crates/rv-core/src/completion.rs#offered` `apps/desktop/crates/rv-core/src/session.rs#mention_people` `apps/desktop/crates/rv-core/src/session.rs#special_mentions` `apps/desktop/crates/rv-core/src/mattermost/actions.rs#mention_people` `apps/desktop/crates/rv-core/src/teams/sync.rs#mention_people` `apps/desktop/crates/rv-gtk/src/composer.rs#bind_mentions` `apps/desktop/crates/rv-ffi/src/writing.rs#mention_suggestions` `apps/desktop/macos/Sources/RocketVibe/Composer.swift` `apps/mobile/lib/mentionCompletion.ts#completeMention` `apps/mobile/lib/mentionCompletion.ts#detectMentionToken` `apps/mobile/lib/emojiCompletion.ts#completeEmoji` `apps/mobile/lib/emojiCompletion.ts#detectEmojiToken` `apps/mobile/ui/mentionCompletion.tsx` `apps/mobile/ui/composer.tsx` `apps/mobile/providers/rocketchat/actions.ts` `apps/mobile/providers/rocketchat/index.ts` `apps/mobile/providers/mattermost/actions.ts` `apps/mobile/providers/mattermost/index.ts` `apps/mobile/providers/vibez/chat.ts` `apps/mobile/providers/vibez/index.ts` `apps/mobile/providers/vibez/transport.ts` `packages/provider-api/src/provider.ts` `packages/provider-slack/src/index.ts` `apps/web/src/app.ts` `packages/provider-api/src/mentions.ts#mentionMatches` `packages/provider-teams/src/mentions.ts#TeamsMentionSearch` `apps/server/src/http.rs#users` `apps/web/src/mention-candidates.ts#mentionCandidates`

**Tests** `apps/desktop/crates/rv-core/src/completion.rs` `apps/desktop/crates/rv-core/tests/session_backends.rs` `apps/mobile/lib/mentionCompletion.test.ts` `apps/mobile/lib/emojiCompletion.test.ts` `packages/provider-teams/src/mentions.test.ts` `apps/server/tests/profiles.rs` `apps/web/tests/mention-candidates.test.ts` `apps/web/tests/composer.mjs`

**Evidence** The maintainer's report and screenshots of 2026-12-19; Teams web's picker (the person, then "Everyone"); the server's `ORDER BY username LIMIT 100` user list. Rocket.Chat's member filter for DMs, its `spotlight` and Mattermost's `users/autocomplete` follow their API documentation, not a probe.

**Revisit** When a server rate-limits these searches, or when Vibez rooms get `@` completion on the desktop.
