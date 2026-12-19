# DEC-20261218-074b03 Voice presence is polled from the SFU every 2 s

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in 0e738bb9c.

**When** 2026-10-06

**What** The server learns who is in a call by polling LiveKit every 2 s from one worker (advisory lock), not from client heartbeats or webhooks; who speaks stays client-side.

**Why** Android suspends JS timers in the background so heartbeats lie, and webhooks would need an inbound endpoint for under 2 s gained; speaking changes too fast for a 2 s snapshot.

**Where** `apps/server/src/voice.rs#reconcile` `apps/server/src/voice.rs#WORKER_LOCK` `apps/server/src/main.rs#reconcile` `apps/server/src/livekit.rs#LiveKit.participants`

**Tests** `apps/server/tests/voice.rs` (members_get_a_microphone_grant_and_the_worker_mirrors_the_sfu)

**Evidence** Moved from brain/decisions.md, section 'Voice'. 0e738bb9c (2026-10-06).

**Revisit** If presence lag above 2 s becomes visible, or LiveKit webhooks become cheap to receive.
