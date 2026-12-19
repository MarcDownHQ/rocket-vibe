# DEC-20261218-fa108f Drafts live in SQLite, not MMKV

**Kind** Rule

**Status** active

**Who** unknown, implemented in 781bc192d against the roadmap's MMKV plan.

**When** 2026-07-10

**What** Composer drafts are saved per room and thread in the account's SQLite database (`drafts` table), debounced at 400 ms.

**Why** With a debounce, async latency is irrelevant, and MMKV would have added a native dependency (full rebuild) while the database already holds all local state.

**Where** `apps/mobile/ui/drafts.ts#useDraft`; `apps/mobile/db/store.ts#createDraftStore`; `apps/mobile/db/upserts.ts#PURGE_MISSING_DRAFTS`; `apps/mobile/ui/deferredDraft.ts`.

**Tests** `apps/mobile/db/upserts.test.ts` `apps/mobile/ui/deferredDraft.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Mobile platform constraints'. Implemented in 781bc192d (2026-07-10).

**Revisit** If drafts must be shared with a native extension that cannot open SQLite.
