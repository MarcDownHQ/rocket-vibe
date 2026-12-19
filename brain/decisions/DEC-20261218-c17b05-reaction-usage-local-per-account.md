# DEC-20261218-c17b05 Reaction usage is counted on the device, per account

**Kind** Rule

**Status** active

**Who** unknown, implemented in 3990b709c.

**When** 2026-10-07

**What** The quick reactions rank the user's own emoji use, stored per account and never sent to the server: in the account's SQLite on mobile (table `emoji_usage`, untouched by purges) and in a small per-account file shared by the desktop apps.

**Why** A habit is not shared data and must not be readable by other devices or the administrator, and one account's habits must not fill another's menu; losing it with the device is acceptable for a ranking.

**Where** `apps/mobile/lib/emojiUsage.ts#QUICK_COUNT`; `apps/mobile/db/store.ts#createEmojiUsageStore`; `apps/mobile/db/migrations/0020_emoji_usage.sql`; `apps/desktop/crates/rv-core/src/emoji_usage.rs#for_account`. `apps/desktop/crates/rv-ffi/src/reactions.rs` `apps/desktop/crates/rv-gtk/src/reactions.rs` `apps/desktop/crates/rv-gtk/src/actions_menu.rs`; `apps/mobile/ui/emojiUsage.ts`

**Tests** `apps/mobile/lib/emojiUsage.test.ts`; `apps/desktop/crates/rv-core/src/emoji_usage.rs` unit tests.

**Evidence** Moved from brain/decisions.md, section 'Data model'. Recorded in f9b97dc32.

**Revisit** If people ask for their quick reactions to follow them across devices.
