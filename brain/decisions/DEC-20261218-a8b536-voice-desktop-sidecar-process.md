# DEC-20261218-a8b536 Desktop voice runs in the rv-voice sidecar process

**Kind** ADR

**Status** active

**Who** Not recorded; implemented in 0028be365.

**When** 2026-10-07

**What** Desktop voice and video run in a separate process, `rv-voice`, which rv-core spawns and speaks to over a versioned JSON pipe protocol; libwebrtc never links into the GTK app or rv-ffi.

**Why** The livekit crate links libwebrtc, shipped only for MSVC on Windows while the GTK app builds with MSYS2, and it must stay out of rv-ffi's static library; a separate process also keeps a WebRTC crash from taking the window down.

**Where** `apps/desktop/crates/rv-core/src/voice.rs#BINARY` `apps/desktop/crates/rv-voice-protocol/src/lib.rs#Command` `apps/desktop/voice/src/main.rs` `apps/desktop/voice/Cargo.toml` `apps/desktop/voice/build.rs` `apps/desktop/voice/.cargo/config.toml` `apps/desktop/voice/scripts/build-linux.sh` `apps/desktop/voice/.gitignore` `apps/desktop/crates/rv-voice-protocol/Cargo.toml`

**Tests** `apps/desktop/crates/rv-core/tests/voice.rs` (handshake, crash, refusal) over `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs`; `.github/workflows/desktop-voice.yml` builds the sidecar per platform

**Evidence** Moved from brain/decisions.md, section 'Voice'. Sidecar added in 0028be365 (2026-10-07).

**Revisit** If libwebrtc ships for the GNU toolchain on Windows and a crash in the call no longer needs isolating.

**Alternatives** Linking the livekit crate into rv-core directly; LiveKit's per-platform SDKs in each UI.

**Consequences** Packages ship a second binary; the sidecar's protocol is versioned and checked at the handshake; frames and keys cross a process boundary (see the loopback video record).
