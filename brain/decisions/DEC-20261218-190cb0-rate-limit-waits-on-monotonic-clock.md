# DEC-20261218-190cb0 Rate-limit waits count on a monotonic clock

**Kind** Rule

**Status** active

**Who** The maintainer decided, after the E2EE request cooldown.

**When** 2026-12-01

**What** A wait after a 429 is a length counted on a monotonic clock (`performance.now()` on mobile, `Instant` on desktop); a deadline saved for a later run is read back clamped to the longest wait the server or app can set (300 s, six hours); an epoch reset (Rocket.Chat's `x-ratelimit-reset`, GitHub's) is turned into a wait once, against the response's `Date` header.

**Why** Setting the clock back held requests refused for as long as the jump and setting it forward skipped the wait; the server's own clock is the only fair reference for its epoch resets, and the server still enforces its limits.

**Where** `apps/mobile/lib/monotonic.ts#savedWait` `apps/mobile/lib/rest.ts` `apps/mobile/lib/appUpdates.ts` `apps/mobile/providers/vibez/transport.ts` `apps/mobile/providers/vibez/emailRecoveryVault.ts` `crates/rv-client/src/lib.rs` `crates/rv-provider/src/rest.rs#delay_after_429`

**Tests** `apps/mobile/lib/monotonic.test.ts` `crates/rv-provider/src/rest.rs` `apps/mobile/lib/appUpdates.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Rate-limit waits count on a monotonic clock (2026-12-01)'. Commits 3f79e5a9b, 1aee09ad8, merged in fc8e57dfe.

**Revisit** If a platform's monotonic clock stops across suspend in a way that skews waits.
