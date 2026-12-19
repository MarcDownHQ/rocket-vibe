# rocket-vibe: standing instructions

Chat clients for **Rocket.Chat**, Mattermost / kChat and our own Vibez server, and that server, in a monorepo. This file is reloaded every session. It holds what is expensive to rediscover.

- `apps/mobile/`: the mobile app, Android first, in Expo / React Native. **Its commands (`npm`, `npx`) run from `apps/mobile/`.**
- `apps/desktop/`: the desktop app, in Rust (UI-free core `rv-core`, GTK 4 + libadwaita interface `rv-gtk`). **Every build runs in the Fedora container of `apps/desktop/docker/`** through `apps/desktop/scripts/build.sh` (fmt, clippy `-D warnings`, tests); `scripts/smoke.sh` and `scripts/e2e*.sh` run it under Xvfb against the test server. Its parity with mobile: see "Parity" below.
- `apps/web/`: the browser client of the Vibez server (React, Vite), compiled into the server's binary and versioned with it (no version, tag or changelog of its own). **Its commands run from `apps/web/`**; a crypto change needs `npm run crypto:build` (Docker).
- `apps/server/`: the Vibez server (crate and binary `vibez`; Rust, Axum, PostgreSQL); `apps/server/scripts/check.sh` is its gate. `crates/`: the Rust shared by the server and the apps (native protocol, client, MLS engine and its bridges), see `brain/architecture/shared-crates.md`.
- `website/`: the showcase site (Astro, built and checked by `.github/workflows/website.yml`, published from `master` to rocket-vibe.marcdown.dev on Cloudflare). **Its commands run from `website/`**; versions and download links are read from the releases at build time.
- `packages/`: the mobile provider code outside the app (`@rocket-vibe/provider-api`, `provider-slack`, `provider-teams`), a root npm workspace (`npm install` and `npm test` at the root), see `brain/architecture/provider-packages.md`.
- `docker/`, `scripts/`: the test servers (Rocket.Chat, Vibez, Mattermost) and their data, shared by the apps.
- **One version per app**: `apps/mobile/app.json` (with `package.json` and `android.versionCode` = major×10000 + minor×100 + patch), `apps/desktop/Cargo.toml` and, for vibez (the server, with the web client shipped inside it), `apps/server/Cargo.toml`; `node scripts/version.mjs mobile|desktop|vibez` reads and checks them. CI (`.github/workflows/`) checks an app only when its files change, and builds its packages (APK, archives, installers) only on a tag or a `workflow_dispatch`; a `mobile-vX.Y.Z` / `desktop-vX.Y.Z` / `vibez-vX.Y.Z` tag publishes the release (vibez's: the Linux binary `vibez-X.Y.Z-linux-x86_64.tar.gz` and the `ghcr.io/marcdownhq/vibez` image, `server-release.yml`), with the version's section of `apps/<app>/CHANGELOG.md` (`apps/server/CHANGELOG.md` for vibez, web client entries included) as notes (Keep a Changelog, required: `node scripts/changelog.mjs mobile|desktop|vibez`). Every visible change to an app goes into its "Unreleased" section, in English.

- `ROADMAP.md`: the decisions and their justification. Rarely moves.
- `apps/mobile/WORKSTREAMS.md`: the debt found by the 2026-07-25 audit, ticked off as it goes. **Source of truth for "what do we fix next".**
- `apps/mobile/EXECUTION.md`: the product CONSTRUCTION checklist, brought back in line with the code on 2026-07-31 (workstream 16): construction is frozen there, and its "After the checklist" section summarises what shipped continuously since.
- `apps/mobile/docs/AUDIT.md`: the dated audit record: mechanism, failure scenario and fix of each finding. Content-frozen, no longer edited.
- `docs/DEV.md`: the environment and the survey of the target server.
- `brain/`: the knowledge base, see "The brain" below.

## The brain (knowledge base)

`brain/` describes how both apps work (architecture, features on the mobile and desktop sides, the Rocket.Chat contract, decisions, glossary of the project vocabulary), so that a developer or an AI understands them **without reading the source**. Entry point: `brain/BRAIN.md`, which leads to the indexes `brain/architecture/index.md` and `brain/features/index.md`, then to the pages. Read it before searching where something lives, and navigate by the indexes rather than by grepping the whole tree. The `brain` skill carries the procedure.

- It is load-bearing: it must stay TRUE. A change that makes a page wrong fixes the page in the same branch (a `docs(brain): …` layer after the behaviour and its tests).
- The code is the source of truth. If the brain contradicts it, fix the brain.
- New feature → `brain/features/<name>.md` (`## Mobile` and `## Desktop` sections), a line in `brain/features/index.md` and in the catalogue of `brain/BRAIN.md`, its rows in `brain/parity.md`. New subsystem → a `brain/architecture/*.md`.
- The why goes into the [decision register](brain/decisions/README.md) (see "Decisions" below), new terms into `brain/glossary.md`. Probed server facts live in [Rocket.Chat facts](brain/architecture/rocket-chat-facts.md) and [Mattermost and kChat facts](brain/architecture/mattermost-facts.md): read them before touching a provider, and add a newly probed fact there first, in the branch that relies on it.
- Other documents keep their own job and the brain links them: the changelogs, `apps/mobile/WORKSTREAMS.md`, `ROADMAP.md`. `apps/mobile/docs/AUDIT.md` is frozen.
- Map sensitive contracts to their code in `brain/impact.json`. A change to mapped code updates the page, or says why not in the commit body: `Brain-unchanged: brain/architecture/e2ee.md | reason`.
- In English, dense, no em-dash, source paths rather than copied code; each page ends with `## Sources`.

## Parity

The four apps (Android, GTK, SwiftUI, Web) aim at the same features, and none is the reference: what one app does first, the others owe. The web app speaks to the Vibez server only: a feature of another server is `n/a` there. `brain/parity.md` keeps the count, row by row, with each app's status (`done`, `partial`, `missing`, `mapped`, `n/a`) and each one's debt.

- Every visible feature reaches all four apps, or its row in `brain/parity.md` says which app owes it (`missing` or `partial`, with what is missing). One or the other, never nothing.
- The row moves in the same branch as the change that moves it (a `docs(brain): …` layer), both ways: an app that catches up sets its cell to `done`, a new feature adds its row with the status of all four.
- `mapped` only when the platform meets the same need another way (Android sharing versus desktop drag and drop), and the note says how. An unintended difference in behaviour is debt, not `mapped`.
- The status is checked in the code of the four apps, not in the changelog or in memory.

## Decisions

Use `mise run why -- <path, symbol, ID or phrase>` before changing a rule. Record who decided what, when, where and why in the [register](brain/decisions/README.md), one file per decision: `mise run decision new <slug>` for a rule, `--adr` appended for an architecture decision. Distinguish the maintainer's requirements from an agent's defaults, keep existing IDs, list them with `mise run decision index`, and follow the [brain skill](.claude/skills/brain/SKILL.md) for the format. The repository is public: no private request, name or chat link in a record.

- Every tracked file outside narrative Markdown is cited by an active record (`**Where**` or `**Tests**`, a `path#symbol` where the rule lives, a pattern only for files sharing one rule). A new file needs a record naming it or a pattern already matching it.
- Every changed file is covered by a new or edited record, or the commit body explains it: `Decision: DEC-…` for a file that record already cites, `Decision-unchanged: path | reason` for an edit that keeps the rule, one line per file.

## The work loop

**Acceptable base version reached (July 2026): the per-step ceremony is lifted.** We now work light:

1. Implement.
2. Keep the reflex of checking that it holds (`npx tsc --noEmit` in `apps/mobile/` and a real launch when the change touches code), but it is no longer a formal exit criterion that blocks.
3. Commit (conventional message) and `git push origin master`. Once per clone, `git config core.hooksPath .githooks`: the pre-commit hook regenerates the Rocket.Chat inventory CI checks (`docs/DEV.md`).
4. Before pushing, run the repository checks: `mise run check` while editing (managed files, decisions, brain links, `.repo/lint`), then `git fetch origin master` and `BASE_REF=origin/master mise run gate` on the committed work (adds the decision and brain checks of the range, `.repo/test` and the security scan of new findings). `mise run audit` scans the whole history. The `.repo/` scripts, `mise-tasks/`, `CLAUDE.md`, `brain/decisions/README.md`, the brain skill and `.github/workflows/{baseline,evidence}.yml` are managed by the shared baseline: change them there, never here.

- **No more systematic `/code-review`.** Review only runs on explicit request.
- No more obligation of a ticked/dated box in `apps/mobile/EXECUTION.md` nor of an `Étape: N.M` trailer (the keyword the history carries). `EXECUTION.md` can still be updated when it clarifies the state, but it is no longer mandatory.

Main branch: **`master`**. Direct commits, no PR.

> Why "prove it by running it" remains a good reflex even without enforcing it: it has already caught a broken `env.sh` I thought was tested, and a `docker compose` that created an admin account **with no password** on a server exposed to the LAN. Rereading code never run is rereading an intention.

## The shell is zsh: three silent-failure traps

1. **A glob with no match is fatal.** `for d in /usr/lib/jvm/*17*` aborts the whole loop if the pattern matches nothing, other candidates included. An unquoted `?` in a URL too: always `curl "…/settings.public?count=0"`. Pass patterns to `find -name "…"`, never to the shell.
2. **An unquoted variable is not word-split.** `for id in $IDS` iterates **once** with the whole string. `$(…)` is split. To loop over a list: `bash -s <<'BASH'`.
3. **A pipe hides the exit code.** `./gradlew … | tail` returns `tail`'s status (0), not the build's. It happened: a failed `assembleRelease` reported as "successful", a nonexistent APK installed on trust. For a build: redirect to a file and test `$?`, or `set -o pipefail`.

Distrust an assertion that passes while no side-effect line was printed: that is an empty test, not a green test.

## Environment

```sh
source apps/mobile/scripts/env.sh     # JAVA_HOME, ANDROID_HOME, PATH, ROOT_URL
cd docker && docker compose up -d     # Rocket.Chat 8.5.1 + MongoDB 8.0 (replica set rs0)
node scripts/seed.mjs                 # test data, idempotent
```

- Linux, Node 24, **Temurin JDK 17.0.19** (enough: RN 0.86 pins `sourceCompatibility 17`, Gradle 9.3.1 accepts 17→24). **JDK 21 not required.**
- Full Android SDK: build-tools 36.0.0, `platforms/android-36`, NDK 27.1.12297006, exactly what the RN 0.86 template requires.
- AVD `duogo_test` (Pixel 7, android-36, `google_apis` image: **Google Play Services are there**, so FCM works on it).
- **No physical phone connected.** The binary criterion of the push *kill gate* (step 2.5b) requires one.
- Android builds **100 % local**: `expo prebuild` + `./gradlew`. **Never EAS.** iOS later, on a Mac.

## Non-negotiable constraints

- **Native components by default.** Firmly forbidden: any UI kit (NativeBase, Tamagui, gluestack, RN Paper), any **WebView** (bounded exceptions recorded in `ROADMAP.md` §4.2: the Jitsi call screen, `apps/mobile/app/call/[callId].tsx`, locked origin, and the kChat/Slack sign-in page, `apps/mobile/ui/signInWebView.tsx`, provider pages only), `react-native-markdown-display`, and **`@gorhom/bottom-sheet`**: bottom sheets are native through `react-native-screens` (`presentation: 'formSheet'`). Every UI dependency is justified in its commit, against `ROADMAP.md` §4.2.
- **Native modules by default, no pure-JS polyfill.** For any heavy computation (crypto, compression, image), prefer a native module (JSI/Nitro) to a pure-JS implementation. E2EE goes through `react-native-quick-crypto` (native OpenSSL `node:crypto` API): `apps/mobile/lib/e2e/crypto.ts` imports `crypto`/`buffer`, Metro aliases them to quick-crypto (`apps/mobile/metro.config.js`), the same imports resolving to `node:crypto` under the Node tests. A native module requires a **dev-client rebuild** (`expo prebuild` + `./gradlew`); a simple Metro reload is not enough.
- **A click outside a modal window closes it, with no action** (user decision, 2026-10-07): every dialog, alert, confirmation, sheet and overlay, in all three apps, closes on a click or tap on its backdrop exactly like Escape or Cancel. That path never runs the destructive or confirming action and never loses typed input silently beyond what Cancel would. Native means: GTK `widgets::close_on_backdrop` on every `adw::Dialog` / `adw::AlertDialog`; Android `Alert.alert(..., {cancelable: true})` and sheets dismissible by tapping outside; SwiftUI an overlay with a backdrop rather than a window-modal `.alert` / `.sheet`, which macOS cannot dismiss that way. A new modal that cannot do it is a bug.
- `android/` and `ios/` are **gitignored** (CNG). Every native customisation goes through a config plugin: in SDK 57, `expo prebuild` wipes and regenerates by default.
- **No secret in the repo.** `.env`, `.env.local`, `google-services.json`, service-account JSON. `.example` files document them.
- Strict TypeScript, zero implicit `any`. `npx tsc --noEmit` is part of every `[code]` exit criterion.
- **New Architecture mandatory** since RN 0.82: `newArchEnabled=false` no longer has any effect. Do not present it as a safety net.
