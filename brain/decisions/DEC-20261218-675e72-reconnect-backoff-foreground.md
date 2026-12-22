# DEC-20261218-675e72 Reconnection: jittered backoff, suspended in background

**Kind** Rule

**Status** active

**Who** unknown, implemented in dc4d17743.

**When** 2026-07-10

**What** Reconnection uses jittered backoff, never reopens a socket in the background, and resets the backoff on return to foreground; 429 answers get a dispersed sleep but no per-route queue.

**Why** Coming back measured 59 ms instead of waiting out a 22.7 s armed timer; the rate window is per minute, so only not emitting calls helps.

**Where** `apps/mobile/lib/reconnect.ts#Reconnector`; `apps/mobile/lib/rest.ts#RestClient`.

**Tests** `apps/mobile/lib/reconnect.test.ts`; `apps/mobile/e2e/flows/03-reconnect.yaml`. `apps/desktop/crates/rv-core/tests/session_shutdown.rs`

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Implemented in dc4d17743 (2026-07-10).

**Revisit** If the app needs live delivery while in the background.
