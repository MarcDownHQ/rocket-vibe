# DEC-20261218-707ff4 GTK 4 and libadwaita, built in a Fedora container, tokens in the keyring

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-09-23

**What** The desktop UI is GTK 4 with libadwaita for Linux, Windows and macOS; every build runs in the Fedora container through apps/desktop/scripts/build.sh (fmt, clippy -D warnings, tests); tokens live in the system keyring, never on disk.

**Why** One toolkit for three systems; the host needs no Rust or GTK headers and builds are reproducible; tokens on disk would be readable by any process.

**Where** `apps/desktop/docker/Dockerfile`; `apps/desktop/scripts/build.sh`; `apps/desktop/crates/rv-desktop/src/secrets.rs`; `apps/desktop/rustfmt.toml`; `apps/desktop/.gitignore`.

**Tests** `.github/workflows/desktop.yml`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. GTK client b87b3bcc5 (2026-09-23).

**Revisit** If libadwaita on Windows or macOS becomes unworkable.
