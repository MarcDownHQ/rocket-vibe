# DEC-20261218-151fbd Vibez ships as one unprivileged bookworm image with the web client inside

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent with the server bootstrap (commit 7a3fa5b4d).

**When** 2026-09-30

**What** The release image builds `vibez` on `rust:1.97-bookworm` with `apps/web/dist` copied in and runs it on `debian:bookworm-slim` (glibc 2.36 or newer) as uid 10001 with `VIBEZ_OBJECTS_DIR=/var/lib/vibez/objects` and the build stage's certificate bundle; CI's integration image (`Dockerfile.native`) wraps an already built binary the same way, and Cargo output stays untracked.

**Why** One self-contained artifact (server plus web client) is what operators deploy, an unprivileged user limits a compromise, and bookworm's glibc sets the oldest host the release archive supports. The slim base has no certificates, and `gcp_auth` refuses a valid Firebase key without them.

**Where** `apps/server/Dockerfile` `apps/server/scripts/check-image.sh` `.github/workflows/server-release.yml` `apps/server/docker/Dockerfile.native` `apps/server/.gitignore`

**Tests** `apps/server/scripts/check-image.sh` `.github/workflows/server-release.yml` `.github/workflows/native-server.yml`

**Evidence** Commits 7a3fa5b4d (Dockerfile), 976d2a698 (Dockerfile.native, 2026-10-24), 6c533cd78 (.gitignore). brain/architecture/server.md, section Tests and release. On 2026-12-25 the 0.16.0 image stopped with `Invalid FCM service account`, and the same image with the bundle added started.

**Revisit** When bookworm leaves support or a static (musl) build is wanted.
