# DEC-20261218-ed1d27 Native Teams call signalling lives in the app

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (2026-11-06).

**When** 2026-11-06

**What** For Teams calls the app speaks the signalling and the voice sidecar only offers and carries the media (`ConnectExternal`); Jitsi and Chime sessions run whole in the sidecar.

**Why** Teams calling needs the account's token refresh and pushes on its Trouter socket, which the app already holds; a second Trouter socket and token copies in the sidecar would duplicate both for no gain. Jitsi and Chime need only what they are handed at the start.

**Where** `apps/desktop/crates/rv-voice-protocol/src/lib.rs#ConnectExternal` `apps/desktop/crates/rv-core/src/voice.rs` `apps/desktop/crates/rv-core/src/teams_call.rs` `crates/rv-teams/src/calling.rs` `apps/desktop/voice/src/main.rs` `apps/desktop/crates/rv-core/examples/teams-test-call.rs` `crates/rv-teams/src/sdp.rs` `crates/rv-teams/src/datachannel.rs` `packages/provider-teams/src/calling.ts` `packages/provider-teams/src/calls.ts` `packages/provider-teams/src/datachannel.ts`

**Tests** `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs` `.github/workflows/desktop-voice.yml` `crates/rv-teams/src/sdp.rs` `crates/rv-teams/src/datachannel.rs` `packages/provider-teams/src/calling.test.ts` `packages/provider-teams/src/calls.test.ts` `packages/provider-teams/src/datachannel.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Native Teams signalling lives in the app, not the sidecar (2026-11-06)'. Commit 8ae578a97. No end-to-end Teams call test exists without a tenant; the fake sidecar covers the command.

**Revisit** If the sidecar must run calls while the app is closed.
