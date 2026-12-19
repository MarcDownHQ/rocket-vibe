# DEC-20261218-490715 Presence, typing and query results are never persisted

**Kind** Rule

**Status** active

**Who** unknown, recorded in c0c368484.

**When** 2026-10-04

**What** Presence, typing, server notes and search, pinned or starred results are kept in memory or rendered from the response, never written to SQLite.

**Why** Stale presence from a cache is worse than none, and these results cannot be kept current by the catch-up.

**Where** `apps/mobile/lib/presence.ts#PresenceEngine`; `apps/mobile/lib/typing.ts`. `apps/desktop/crates/rv-gtk/src/marked.rs` `apps/desktop/crates/rv-core/src/info.rs` `apps/desktop/crates/rv-core/src/native/live.rs` `apps/desktop/crates/rv-core/src/native/search.rs`; `apps/mobile/providers/vibez/live.ts`; `apps/mobile/ui/presence.ts#usePresence`; `apps/mobile/ui/activity.ts#useActivity`; `apps/mobile/ui/privateNoteStore.ts#setPrivateNote`; `apps/mobile/ui/privateNotes.tsx`; `apps/mobile/app/marked-messages.tsx`; `apps/mobile/app/room-members.tsx`; `apps/mobile/app/presence.tsx` `apps/mobile/lib/activity.ts#ActivityEngine`; `crates/rv-provider/src/live.rs`; `packages/provider-api/src/typing.ts`

**Tests** `apps/mobile/lib/presence.test.ts`; `apps/mobile/lib/typing.test.ts`; `apps/mobile/providers/vibez/live.test.ts`; `apps/mobile/providers/vibez/search.test.ts`. `apps/mobile/lib/activity.test.ts`; `crates/rv-provider/src/live.rs`

**Evidence** Moved from brain/decisions.md, section 'Data model'. Earliest record is the brain's creation (c0c368484); the original decision date is not recorded.

**Revisit** If an offline view of pinned or starred messages is wanted.
