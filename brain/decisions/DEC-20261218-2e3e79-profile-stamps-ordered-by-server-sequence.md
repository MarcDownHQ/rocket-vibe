# DEC-20261218-2e3e79 Profile stamps are ordered by a server sequence

**Kind** ADR

**Status** active

**Who** Unknown who chose it; implemented by an agent after a CI failure of the Swift profile test.

**When** 2026-12-01

**What** The server keeps `users.profile_seq`, bumped by the trigger that rotates `profile_version`, and sends it as an optional `seq` on `ProfileStamp` and `UserProfile`; rv-core, the mobile Vibez store and the web client skip a stamp older than the newest they hold, and apply a stamp without `seq` (an older server) as before.

**Why** A live frame read before an avatar change was applied after the change's own refresh and the identity caches overwrote whatever came last, so a removed photo stayed current; `profile_version` is a random UUID that only tells different, not newer.

**Where** `apps/server/migrations/0071_profile_seq.sql` `apps/server/src/profiles.rs` `apps/server/src/live.rs` `crates/rv-protocol/src/profiles.rs#ProfileStamp` `apps/desktop/crates/rv-core/src/native/store/profiles.rs#save_identities` `apps/mobile/providers/vibez/store.ts#profileIdentities` `apps/web/src/app.ts#newerProfile` `apps/desktop/crates/rv-core/src/native/profiles.rs`

**Tests** `apps/server/tests/profiles.rs` `apps/desktop/crates/rv-core/tests/native_profiles.rs` `apps/mobile/providers/vibez/store.test.ts` `apps/web/tests/app-lifecycle.test.ts` `apps/mobile/providers/vibez/profiles.test.ts` `apps/mobile/providers/vibez/profilePresentation.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Profile stamps are ordered by a server sequence, not by arrival (2026-12-01)'. Commit b700344e8.

**Revisit** When every supported server sends `seq`, drop the no-seq fallback.

**Alternatives** Keep last-arrival-wins and make the test tolerate eventual consistency.

**Consequences** A restore that brings `profile_seq` back without changing `data_epoch` would freeze cached identities until the sequence catches up, so a restore must change the epoch.
