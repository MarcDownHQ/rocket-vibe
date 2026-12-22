# DEC-20261218-50c9c4 Separate Rust workspaces with their locks kept in step

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-10

**What** The Rust code stays in several workspaces, and `scripts/cargo-locks.mjs` requires one version per semver-compatible line across all `Cargo.lock` files (`--sync` aligns them); the unused MLS spike crate was removed.

**Why** One workspace would undo deliberate separations (the voice sidecar keeps libwebrtc out of the desktop build, `rv-crypto-web` has its own wasm release profile, the Android libraries build apart), while a fix to a shared crate must still reach every app.

**Where** `scripts/cargo-locks.mjs` `apps/desktop/Cargo.lock` `apps/desktop/voice/Cargo.lock`; `Cargo.toml` (the root workspace: server and shared crates, the rest excluded) and its `Cargo.lock`; `crates/rv-voice-mobile/Cargo.lock`. `crates/rv-crypto/Cargo.toml` `crates/rv-crypto/Cargo.lock` `crates/rv-crypto-mobile/Cargo.toml` `crates/rv-crypto-mobile/Cargo.lock` `crates/rv-crypto-web/Cargo.toml` `crates/rv-crypto-web/Cargo.lock` (the crypto workspaces kept apart: the private engine, the Android cdylib and the wasm build with its own release profile)

**Tests** `.github/workflows/cargo-locks.yml`.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Implemented in 2b29a5a06.

**Revisit** If Cargo gains per-member profiles and target isolation that allow one workspace.
