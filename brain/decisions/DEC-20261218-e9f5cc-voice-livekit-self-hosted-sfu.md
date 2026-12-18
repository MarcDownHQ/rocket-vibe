# DEC-20261218-e9f5cc Voice runs on a self-hosted LiveKit SFU

**Kind** ADR

**Status** active

**Who** Not recorded who chose LiveKit; implemented in 0e738bb9c (server) and 66c304d8c, 0028be365 (clients).

**When** 2026-10-06

**What** Voice and video go through a self-hosted LiveKit SFU; the Vibez server only mints short join tokens, grants publish rights and mirrors who is connected.

**Why** LiveKit carries WebRTC, TURN and simulcast and has native SDKs for every client we ship (Android, Swift, Rust, JS), which a home-made SFU would have to rebuild.

**Where** `apps/server/src/livekit.rs#LiveKit.join_token` `apps/server/src/voice.rs#join` `docker/compose.voice.yml` `docker/livekit.yaml` `crates/rv-protocol/src/voice.rs#VoiceGrant` `apps/server/migrations/0049_voice.sql` `apps/desktop/crates/rv-core/src/native/voice.rs`

**Tests** `apps/server/tests/voice.rs` checks grants, the worker mirroring the SFU and token claims against a fake LiveKit Twirp API `apps/desktop/crates/rv-core/tests/native_voice.rs`

**Evidence** Moved from brain/decisions.md, section 'Voice'. Server code 0e738bb9c (2026-10-06), brain page a7e5c470a (2026-10-07). See brain/features/voice.md.

**Revisit** If LiveKit's licence, SDK support for one of our platforms, or the self-hosting cost changes.

**Alternatives** A home-made SFU over the native protocol; a hosted service (LiveKit Cloud, Jitsi as a service).

**Consequences** Every deployment that wants voice runs a LiveKit container next to Vibez; clients depend on LiveKit's SDK versions; the server never relays media.
