# DEC-20261218-5a2d5d The web client ships under the Vibez server's version

**Kind** ADR

**Status** active

**Who** The maintainer chose the name Vibez. Who decided to fold the web client's version into the server's is not recorded; implemented in f7459e908 and 14960d3dc.

**When** 2026-10-14

**What** The server and its web client share one version (`apps/server/Cargo.toml`, matched by the root Cargo.lock), one changelog (`apps/server/CHANGELOG.md`, the former web releases folded under the server release that shipped them) and one tag `vibez-vX.Y.Z`, which publishes the Linux archive and the ghcr.io/marcdownhq/vibez image. The web client has no version, tag or changelog of its own.

**Why** The web client reaches anyone only compiled into the server binary, so its own version said nothing about what was deployed: web 0.6.0 went out inside server 0.5.0 without fixes that landed hours later.

**Alternatives** Keep separate web-v and server-v tags; keep a web version and name it in the server's release notes.

**Consequences** Every visible web change goes into the server's Unreleased section; a web-only fix needs a server release.

**Where** `scripts/version.mjs#vibez`, `scripts/changelog.mjs`, `.github/workflows/server-release.yml`, `.github/workflows/server-image.yml`, `apps/server/Cargo.toml`

**Tests** `.github/workflows/server-release.yml` runs scripts/version.mjs and scripts/changelog.mjs against the tag

**Evidence** Moved from brain/decisions.md, section 'The server is Vibez (2026-10-14)'. Commits f7459e908 (ship the web client under the server's version) and 14960d3dc (binary, image and release tags named vibez). No dedicated test beyond the release workflow's checks.

**Revisit** If the web client is ever served or deployed apart from the server binary.
