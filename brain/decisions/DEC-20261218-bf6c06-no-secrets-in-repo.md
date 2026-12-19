# DEC-20261218-bf6c06 No secrets in the repository

**Kind** Rule

**Status** active

**Who** The maintainer (standing instructions).

**When** 2026-07-09

**What** Secrets (`.env*`, Firebase and service-account JSON, SMTP and GIPHY configs) are gitignored and documented by tracked `.example` files.

**Why** The repository is public; a committed secret is published for good.

**Where** `.gitignore` `docker/.env.example` `docker/.env.native.example` `docker/smtp.example.json` `apps/server/giphy.example.json` `.dockerignore` (keeps env files and service-account JSON out of Docker build contexts); `apps/mobile/.gitignore`

**Tests** `.github/workflows/baseline.yml` runs the repository security scan

**Evidence** Moved from brain/decisions.md, section 'Repository and process'. First .example file 48cf06e6b (2026-07-09); entry written in 0dd3a645d (2026-10-04).

**Revisit** If a secret manager replaces local files.
