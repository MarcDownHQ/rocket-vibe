# DEC-20261219-1dfee6 The PR workload is the web client's start to sign-in

**Kind** Rule

**Status** active

**Who** The maintainer asked for the baseline's project-owned scenario to be written (2026-12-19); the implementing agent chose the web client as its subject and the sign-in screen as its scene.

**When** 2026-12-19

**What** `.repo/scenario.py` measures, for a change under `apps/web/`, the time from a cold start to the sign-in form: `.repo/scenes/signin.mjs` serves the committed `apps/web/dist` on fixed port 41730, refuses every `/api/` call with 401, blocks any other origin, launches headless Chromium through the client's own Playwright and waits for the password field; with `--capture` it saves `signin.png` at 1280x800 for the visual comparison. No Rust workload is declared, because the server's tests live in its library and the harness only runs binary tests.

**Why** The web client is the one app the harness can start on a hosted runner without a device, a display server or a real server, and building from the committed `dist/` keeps both revisions comparable with no crypto or wasm toolchain; refusing the API keeps the scene deterministic and offline, as the workload contract requires.

**Where** `.repo/scenario.py` `.repo/scenes/signin.mjs`

**Tests** `.github/workflows/evidence.yml` runs the comparison on pull requests touching the web client; checked locally against the committed build on 2026-12-19.

**Evidence** Workload contract of the shared baseline (fixed inputs, no providers, no secrets); master takes direct merges, so the comparison only runs when a pull request is opened.

**Revisit** When rocket-vibe starts using pull requests routinely, or when the sign-in screen stops being the first thing the web client shows.
