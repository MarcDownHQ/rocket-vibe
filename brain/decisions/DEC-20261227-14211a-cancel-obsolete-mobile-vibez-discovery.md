# DEC-20261227-14211a Cancel obsolete mobile Vibez discovery

**Kind** Rule

**Status** active

**Who** The implementing agent chose the cancellation boundary for the mobile reconnect fix.

**When** 2026-12-27

**What** Each mobile Vibez connection generation owns an abort signal for its discovery GETs, including identity checks after snapshots. Disconnect invalidates the generation and aborts those reads. Live requests keep the transport's 15 second timeout. Other requests, including writes, retain their own lifetimes.

**Why** A discovery request without a reply held the only reconnect slot until timeout after a suspend and resume. Aborting that read frees the slot. Generation checks still discard late replies from transports that ignore cancellation.

**Where** `apps/mobile/providers/vibez/chat.ts#connectionDiscovery`

**Tests** `apps/mobile/providers/vibez/discovery.test.ts` `apps/mobile/scripts/bench-vibez-discovery.mjs`

**Evidence** Against 00c48c835, with a mocked 200 ms round trip, elapsed resume to online dropped from 14,517 ms to 1,012 ms. See [mobile transport](../architecture/mobile-transport.md) for reproduction.

**Revisit** If connection attempts can overlap or discovery gains side effects.
