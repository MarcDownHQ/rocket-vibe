# DEC-20261218-eef039 Desktop updates install only what the release key signed

**Kind** ADR

**Status** active

**Who** The maintainer decided, from the 2026-11 review of the core. The implementing agent chose minisign over GPG or a checksum list.

**When** 2026-11-30

**What** Desktop releases are signed with minisign (ed25519 over BLAKE2b-512) by the release job from a key kept in GitHub secrets; the app pins the public key in `update::RELEASE_PUBLIC_KEY` and refuses any download without a valid `<asset>.minisig`; the workflow fails a tag build while the key is a placeholder, and `ROCKET_VIBE_RELEASES` moves the release list only in a debug build.

**Why** The updater used to replace the AppImage or binary, or run the Windows setup, on HTTPS and a length check alone, so anyone able to publish a release asset could run code on every desktop that updates. Minisign is one small key, one signature per asset, a tool on every runner and a dependency-free streaming pure-Rust verifier.

**Where** `apps/desktop/crates/rv-core/src/update.rs#RELEASE_PUBLIC_KEY` `apps/desktop/crates/rv-core/Cargo.toml` `.github/workflows/desktop.yml` `apps/desktop/scripts/install.sh` `apps/desktop/crates/rv-gtk/src/updater.rs`

**Tests** `apps/desktop/crates/rv-core/src/update.rs` `apps/desktop/crates/rv-core/tests/fixtures/update/*`

**Evidence** Moved from brain/decisions.md, section 'Desktop updates install only what the release key signed (2026-11-30)'. Commit 46f2fa0be.

**Revisit** If the release key is compromised or rotated, or the SwiftUI app gains an updater.

**Alternatives** A GPG-signed checksum list; HTTPS and length checks only.

**Consequences** Losing the minisign key means shipping an update that pins a new key through a manual install; the SwiftUI app has no updater to sign for.
