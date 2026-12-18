# DEC-20261218-269ae6 Threads chips count a direct conversation as participated

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-11-07

**What** The chips All, Participated, Mentioned and Others filter loaded entries client-side; a thread in a 1:1 or group DM counts as participated; a short filtered list reads on by itself at most 4 extra pages per user action, then offers Load more.

**Why** No server filters by participation; in a direct conversation every thread is addressed to me; the page cap keeps a rare chip from silently walking a whole account.

**Where** `apps/desktop/crates/rv-core/src/thread_inbox.rs#participated` `apps/desktop/crates/rv-core/src/thread_inbox.rs#EXTRA_PAGES` `apps/mobile/lib/threadInbox.ts#THREAD_FILL_PAGES` `apps/web/src/thread-inbox.ts` `apps/desktop/macos/Sources/RocketVibeKit/ThreadInboxModel.swift` `packages/provider-api/src/threadScope.ts#threadParticipated`

**Tests** `apps/mobile/lib/threadInbox.test.ts` `apps/desktop/macos/Tests/RocketVibeKitTests/ThreadInboxTests.swift` `apps/desktop/crates/rv-core/tests/native_thread_inbox.rs` `packages/provider-api/src/threadScope.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Threads chips: a direct conversation counts as participated (2026-11-07)'. Commit c13cd3b2e.

**Revisit** If a server starts filtering threads by participation.
