# Working on rocket-vibe

The detail behind [AGENTS.md](AGENTS.md): where things live, how versions and releases work, the local environment and the traps of this shell. Knowledge about the apps themselves is in [the brain](brain/BRAIN.md).

## Layout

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
- `brain/`: the knowledge base, entry point `brain/BRAIN.md`.

## The work loop

The per-step ceremony was lifted once the base version was reached (July 2026): no ticked box in `apps/mobile/EXECUTION.md` and no `Étape: N.M` trailer (the history still carries that keyword). `EXECUTION.md` may still be updated when it clarifies the state. Once per clone, `git config core.hooksPath .githooks`: the pre-commit hook regenerates the Rocket.Chat inventory that CI checks (`docs/DEV.md`); in a fresh worktree without `node_modules` it skips silently, so run it before committing provider code there.

> Why "prove it by running it" stays a reflex: it has caught a broken `env.sh` thought tested, and a `docker compose` that created an admin account **with no password** on a server exposed to the LAN. Rereading code never run is rereading an intention.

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

## The shell is zsh: three silent-failure traps

1. **A glob with no match is fatal.** `for d in /usr/lib/jvm/*17*` aborts the whole loop if the pattern matches nothing, other candidates included. An unquoted `?` in a URL too: always `curl "…/settings.public?count=0"`. Pass patterns to `find -name "…"`, never to the shell.
2. **An unquoted variable is not word-split.** `for id in $IDS` iterates **once** with the whole string. `$(…)` is split. To loop over a list: `bash -s <<'BASH'`.
3. **A pipe hides the exit code.** `./gradlew … | tail` returns `tail`'s status (0), not the build's. It happened: a failed `assembleRelease` reported as "successful", a nonexistent APK installed on trust. For a build: redirect to a file and test `$?`, or `set -o pipefail`.

Distrust an assertion that passes while no side-effect line was printed: that is an empty test, not a green test.

## Constraints in detail

- **Native components by default.** Firmly forbidden: any UI kit (NativeBase, Tamagui, gluestack, RN Paper), any **WebView** (bounded exceptions recorded in `ROADMAP.md` §4.2: the Jitsi call screen, `apps/mobile/app/call/[callId].tsx`, locked origin, and the kChat/Slack sign-in page, `apps/mobile/ui/signInWebView.tsx`, provider pages only), `react-native-markdown-display`, and **`@gorhom/bottom-sheet`**: bottom sheets are native through `react-native-screens` (`presentation: 'formSheet'`). Every UI dependency is justified in its commit, against `ROADMAP.md` §4.2.
- **Native modules by default, no pure-JS polyfill.** For any heavy computation (crypto, compression, image), prefer a native module (JSI/Nitro) to a pure-JS implementation. E2EE goes through `react-native-quick-crypto` (native OpenSSL `node:crypto` API): `apps/mobile/lib/e2e/crypto.ts` imports `crypto`/`buffer`, Metro aliases them to quick-crypto (`apps/mobile/metro.config.js`), the same imports resolving to `node:crypto` under the Node tests. A native module requires a **dev-client rebuild** (`expo prebuild` + `./gradlew`); a simple Metro reload is not enough.
- **A click outside a modal window closes it, with no action** (user decision, 2026-10-07): every dialog, alert, confirmation, sheet and overlay, in all three apps, closes on a click or tap on its backdrop exactly like Escape or Cancel. That path never runs the destructive or confirming action and never loses typed input silently beyond what Cancel would. Native means: GTK `widgets::close_on_backdrop` on every `adw::Dialog` / `adw::AlertDialog`; Android `Alert.alert(..., {cancelable: true})` and sheets dismissible by tapping outside; SwiftUI an overlay with a backdrop rather than a window-modal `.alert` / `.sheet`, which macOS cannot dismiss that way. A new modal that cannot do it is a bug.
- `android/` and `ios/` are **gitignored** (CNG). Every native customisation goes through a config plugin: in SDK 57, `expo prebuild` wipes and regenerates by default.
