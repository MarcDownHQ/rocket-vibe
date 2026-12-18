# DEC-20261218-06592b The showcase site is static and reads versions from the releases

**Kind** Rule

**Status** active

**Who** unknown, implemented in c9f3f54c8 (site brought into the monorepo) and f941eca26 (Cloudflare publishing).

**When** 2026-12-07

**What** The showcase site in `website/` is a static Astro build (strict TypeScript) published from `master` only, as an assets-only Cloudflare Worker on rocket-vibe.marcdown.dev; versions and download links are read at build time from the repository's latest `desktop-v`, `mobile-v` and `vibez-v` releases, the workflow rebuilds every day, and when GitHub is unreachable the build falls back on the committed `snapshot.json` instead of failing.

**Why** A release must show on the site without a hand edit or a site commit, and a static build needs no server to run or secure; the daily rebuild picks up releases cut since the last push, and the snapshot keeps a GitHub outage from breaking a deploy.

**Where** `website/src/data/live.ts` `website/src/data/snapshot.json` `website/scripts/snapshot.mjs` `website/astro.config.mjs` `website/wrangler.jsonc` `website/package.json` `website/package-lock.json` `website/tsconfig.json` `website/.gitignore` `.github/workflows/website.yml`

**Tests** `.github/workflows/website.yml` runs npm run check and npm run build on every push touching website/ and daily; no dedicated test exists

**Evidence** c9f3f54c8 (2026-12-07, "bring the showcase site into the monorepo"); f941eca26 (2026-12-10, "an assets-only Cloudflare Worker at rocket-vibe.marcdown.dev"); `website/README.md` describes the data flow. Who chose Astro and Cloudflare is not recorded.

**Revisit** If the site needs per-request content (a server), or the release tags change prefix.
