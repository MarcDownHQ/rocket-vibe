# DEC-20261218-d6ea81 The built web client is committed and embedded in the server binary

**Kind** Rule

**Status** active

**Who** The maintainer requested a browser client delivered by the Vibez server; committing the built bundle and embedding it at compile time was the implementing agent's choice, implemented in 6eda44807.

**When** 2026-10-08

**What** The built client (`apps/web/dist`: `index.html`, `sw.js`, `manifest.webmanifest` and content-hashed `assets/`) is committed; `apps/server/build.rs` embeds it and fails without `dist/index.html`, `web.rs` serves only the shell routes and `/assets/*` (hashed assets immutable for a year, shell, worker and manifest `no-store`, an unknown asset or API route 404), and CI rebuilds it and fails when the committed copy differs.

**Why** A vibez build (cargo or the Docker image) needs no Node toolchain, the client ships under the server's version, and what users get is exactly the bundle that was reviewed and tested.

**Where** `apps/server/build.rs` `apps/server/src/web.rs#serve` `apps/web/dist/index.html` `apps/web/dist/sw.js` `apps/web/dist/manifest.webmanifest` `apps/web/dist/assets/*`

**Tests** `.github/workflows/web-client.yml` (git diff --exit-code on dist after npm run build) `apps/server/src/web.rs` (serves_root_and_room_navigation_without_database_or_node, missing_api_and_asset_are_never_successful_html) `apps/web/tests/features.mjs` (worker-served shell and offline reload)

**Evidence** 6eda44807 (2026-10-08) added `dist/` and the server embedding; brain/architecture/web-client.md, 'Delivery and design' and 'Build, run and release'.

**Revisit** If the server build gains a Node step of its own (a web build inside the server's Dockerfile), stop committing `dist/`.
