# DEC-20261218-5293c0 A personal client for a self-hosted Rocket.Chat 8.x

**Kind** Rule

**Status** active

**Who** The maintainer, who also administers the target server.

**When** 2026-07-09

**What** rocket-vibe is a personal, faster and more reliable client for one self-hosted Rocket.Chat 8.x server (8.5 LTS), not a general product, and the local Rocket.Chat test server is pinned to 8.5.1 to match it.

**Why** Being administrator of the target server is what makes direct push and server-side patches feasible, and testing against the same minor version keeps probed server facts true for the real target.

**Where** `docker/compose.yml` pins RC_VERSION to 8.5.1; `scripts/seed.mjs` seeds its test data; `scripts/inventory-rocketchat.mjs` records the Rocket.Chat routes the clients call; `scripts/emojis-seed.mjs` holds the seed's frozen custom emojis; `.githooks/pre-commit` regenerates `docs/protocol/rocketchat-inventory.json` from the staged content.

**Tests** `.github/workflows/inventory.yml` checks the Rocket.Chat inventory against the code.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Roadmap commit 687585f4c (2026-07-09) set the target; the 8.5.1 pin is in 48cf06e6b.

**Revisit** When the target server moves to Rocket.Chat 9.x or the project accepts users beyond the maintainer's servers.
