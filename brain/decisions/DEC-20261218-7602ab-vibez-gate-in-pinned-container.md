# DEC-20261218-7602ab The Vibez gate runs in a pinned toolchain container

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent with the server bootstrap (commit 7a3fa5b4d).

**When** 2026-09-30

**What** `apps/server/scripts/check.sh` (fmt, clippy `-D warnings`, tests, vector, schema and generated-file checks) runs locally in the Compose `check` profile on an image built from `rust:1.97-bookworm` with Node 24, the same toolchain CI uses.

**Why** The gate mixes Rust and Node checks; one pinned image keeps local and CI results identical regardless of the developer's host.

**Where** `apps/server/docker/Dockerfile.check` `apps/server/scripts/check.sh`

**Tests** `.github/workflows/native-server.yml`

**Evidence** Commit 7a3fa5b4d. brain/architecture/server.md, section Tests and release.

**Revisit** When the Rust or Node pin moves (bump this image with CI).
