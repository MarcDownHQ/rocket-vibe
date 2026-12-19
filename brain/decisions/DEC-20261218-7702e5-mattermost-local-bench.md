# DEC-20261218-7702e5 Mattermost behaviour is probed on a pinned local bench

**Kind** Rule

**Status** active

**Who** unknown, implemented in 5a5d8d6ff with the Mattermost provider.

**When** 2026-10-08

**What** Mattermost facts the apps rely on are probed on a local `mattermost/mattermost-preview` container pinned to one version (11.11.1), bound to localhost unless `MM_BIND` says otherwise and seeded idempotently by `scripts/seed-mattermost.mjs`; probe scripts refuse any host but localhost or the emulator's `10.0.2.2`.

**Why** The provider's contract (`docs/MATTERMOST.md`, brain/architecture/mattermost-facts.md) must be read on a known server, not guessed; pinning the version ties each probed fact to the server it was read on, and since the preview image's admin password is committed, the port and the probes stay on this machine.

**Where** `docker/compose.mattermost.yml` `scripts/seed-mattermost.mjs` `scripts/probe-mattermost-search.mjs`

**Tests** `scripts/probe-mattermost-search.mjs` asserts the search scoping on the bench; `scripts/probe-room-rename.mjs` probes renames on it

**Evidence** 5a5d8d6ff (2026-10-08, "a Mattermost test server and its seed"); 1f116cd68 (2026-10-11) added the search probe. The compose file's header states the pinning and binding reasons. No CI job runs the bench.

**Revisit** When kChat's server version or upstream Mattermost moves far enough that probed facts may have changed (bump the pin and re-probe).
