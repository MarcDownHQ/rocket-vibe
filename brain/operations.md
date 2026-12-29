# Operations

How to set up a machine, run the shared Rocket.Chat test server, build and run each app, and how CI, versions, releases and secrets work. Everything is local: the mobile app builds with `expo prebuild` and Gradle (never EAS), the desktop app inside a Fedora container.

## Environment (`apps/mobile/scripts/env.sh`)

`source apps/mobile/scripts/env.sh` prepares a shell for Android work. It is idempotent (PATH entries are not stacked) and:

- finds a JDK 17 to 24 by asking `javac -version`, not by reading the directory name (`jdk1.8.0_171` contains "17"), newest first with `sort -V`, under `~/android-build` then `/usr/lib/jvm`;
- finds the Android SDK in `~/Android/Sdk`, `~/Android/sdk` or `/opt/android-sdk`;
- exports `JAVA_HOME`, `ANDROID_HOME`, `ANDROID_SDK_ROOT`, and prepends `platform-tools`, `emulator` and `cmdline-tools/latest/bin` to `PATH`;
- recomputes `ROOT_URL=http://<LAN IP>:3000` on every source (the IP changes with DHCP, VPN, Wi-Fi), exports `RV_LAN_IP`, and leaves `ROOT_URL` unset rather than `http://:3000` when there is no default route;
- sources `~/.config/rocket-vibe/signature.env` when present (the release signing key, see Secrets).

Overrides: `RV_JDK_HOME`, `RV_ANDROID_HOME`, `RV_ROOT_URL`; `RV_ENV_VERBOSE=1` prints what was exported. The script fails (returns 1) when no JDK or SDK is found.

`ROOT_URL` is the LAN IP, not `10.0.2.2`, because a physical phone must reach the server and Rocket.Chat builds push payloads and deep links from it. The emulator reaches it with `adb reverse tcp:3000 tcp:3000`. The reference AVD is `duogo_test` (Pixel 7, android-36, `google_apis` x86_64, so FCM works).

## Test server (`docker/`)

```sh
cd docker && cp .env.example .env && chmod 600 .env   # set ROOT_URL and ADMIN_PASS
node patch-push.mjs                                    # once per RC_VERSION
docker compose up -d
curl -sf "$ROOT_URL/api/info"                          # {"version":"8.5",...}
node ../scripts/seed.mjs
```

- `compose.yml` runs Rocket.Chat `8.5.1` and MongoDB `8.0` as project `rocket-vibe`. MongoDB's healthcheck initiates replica set `rs0` itself, only on error code 94 (`NotYetInitialized`), and turns healthy once the node is `PRIMARY`; Rocket.Chat waits for that.
- `ROOT_URL` and `ADMIN_PASS` use `${VAR:?message}`: `up` fails at once without `docker/.env` instead of creating an `admin` account with an empty password on a LAN-exposed server.
- `OVERWRITE_SETTING_Show_Setup_Wizard=completed` gets the admin UI past the setup wizard. Settings meant to be toggled during tests (2FA, `Push_*`, E2E) deliberately have no `OVERWRITE_SETTING_`.
- `MONGO_OPLOG_URL` is absent on purpose: removed in 8.0.0.
- On a Linux kernel 6.19 or later set `MONGODB_VERSION=8.0.4-ubi8` in `.env`: mongod 8.0.5+ refuses to start there.

### The push-patched bundle (`docker/patch-push.mjs`)

The compose file bind-mounts `docker/patched/app-${RC_VERSION}.js` over the server bundle with `create_host_path: false`, so **`up` fails until `node docker/patch-push.mjs` has been run for that version** (output gitignored). The script extracts `app.js` from the image and applies two edits, each anchored on a snippet that must appear exactly once and keeping the line count so `app.js.map` stays aligned: gateway routing skips tokens whose `appName` is `rocket-vibe` (ours go native through our Firebase project, the official apps keep the gateway), and an `apns` block (`mutable-content`, `thread-id`) is added to the FCM message. `node docker/patch-push.mjs <image:tag>` patches another image, such as production's. Details in [features/notifications.md](features/notifications.md).

### Seed data (`scripts/seed.mjs`)

Reads `docker/.env` (it is authoritative: a different `$ROOT_URL` in the shell only triggers a warning), logs in as the admin and creates, idempotently:

- users `alice` / `alice-dev-2026` and `bob` / `bob-dev-2026`, created unverified so email 2FA never locks them out;
- public channel `test-public` (alice, bob), private group `test-prive` (alice), a DM with alice;
- custom emoji `party_parrot` (animated GIF, alias `parrot`) and `shipit` (PNG), from `scripts/emojis-seed.mjs`;
- 12 messages in each of the three rooms and a thread of 3 replies in `test-public`.

Each message carries a `[seed i/n]` marker; a rerun reads the history and posts only the missing indices, so a run killed halfway resumes. REST 429s are retried using `x-ratelimit-reset`. `npm run seed` in `apps/mobile` runs the same script. `scripts/spike-ddp.mjs` is the throwaway phase-0 DDP spike, kept for reference.

## Mobile: build and run

All commands run from `apps/mobile/`.

```sh
npm install                 # postinstall runs patch-package
source scripts/env.sh
npm run prebuild            # expo prebuild --platform android --clean: regenerates android/
npm run android             # expo run:android: debug build, install, start Metro
npm start                   # Metro only (expo start --dev-client)
```

- `android/` and `ios/` are gitignored and wiped by every prebuild; native changes go through config plugins in `plugins/`. Adding or changing a native module needs a prebuild and a Gradle build, not a Metro reload.
- `google-services.json` must sit in `apps/mobile/` (referenced by `app.json`), its `package_name` equal to `dev.marcdown.rocketvibe`, or the GMS Gradle plugin refuses to build.
- Cleartext HTTP is allowed only in the debug variant (Expo's generated `src/debug/AndroidManifest.xml`). A release APK cannot reach `http://…:3000`: use a debug build and Metro against the local server.
- Google Play bundle (arm64-v8a and x86_64): in `apps/mobile`, run `source scripts/env.sh && npm run bundle:play` with the release key and Firebase configuration in place. Expo regenerates Android settings and Gradle excludes the APK updater for that invocation. Python 3 checks the resulting `android/app/build/outputs/bundle/release/app-release.aab` for installer permissions, components and bytecode. The command does not upload anything. See [mobile updates](features/mobile-updates.md).
- Release: `source scripts/env.sh && cd android && ./gradlew assembleRelease`, then `adb install -r app/build/outputs/apk/release/app-release.apk`. `plugins/with-signature-release.js` signs with the app's own key from `RV_KEYSTORE*` and makes any Release task fail when `RV_KEYSTORE` is empty, rather than falling back to the debug key (an APK signed with another key will not install over the previous one).
- Checks: `npx tsc --noEmit` (or `npm run typecheck`), `npm run lint`, `npm test`. `npm run db:generate` regenerates Drizzle migrations; `npm run emojis:generate` the emoji table; `npm run icons:generate` the icon font (`assets/fonts/RocketVibeIcons.ttf`) and its table from `assets/icons/*.svg`, which `ui/icons.test.ts` checks.
- For [iOS](../docs/DEV.md#ios), run the Expo prebuild on a Mac, then use `scripts/ios-simulator-build.sh` and `scripts/ios-simulator-launch.sh`. The simulator can use a placeholder Firebase plist.

Pipes hide exit codes in zsh scripts: for a Gradle build, redirect to a file and test `$?`, or `set -o pipefail`.

## Desktop: build and run

All commands run from `apps/desktop/`.

| Command | What it does |
|---|---|
| `scripts/build.sh` | Builds image `rocket-vibe-rs-build` from `docker/Dockerfile` (Fedora 44), caches cargo in volume `rv-cargo`, then runs `cargo fmt --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace`, `cargo build --workspace`. `PROFILE=release` switches the profile. |
| `./target/debug/rocket-vibe` | Runs on a Fedora 44 host with Vulkan or OpenGL 4. |
| `scripts/install-desktop.sh` | After `PROFILE=release scripts/build.sh`: installs a launcher entry pointing at this checkout's release binary, icons, and the `rocketvibe://` handler. |
| `scripts/smoke.sh`, `scripts/e2e.sh`, `scripts/e2e-actions.sh`, `scripts/coverage.sh` | Headless runs and coverage in the build image, see [architecture/testing.md](architecture/testing.md). |
| `scripts/package-linux.sh <version> <deb\|rpm\|archlinux> <out>` | The .deb, .rpm or Arch package (`packaging/nfpm.yaml`, nfpm downloaded at a pinned digest when absent) of a release build and the prebuilt sidecars: `/usr/bin` (app, `rv-voice`, `rv-screen-audio`), the launcher entry, the D-Bus activation file, icons, docs; each format's library dependencies by name. The .deb is built on Debian 13 (`scripts/package-build.sh`: libadwaita 1.6, which Ubuntu 24.04 lacks), the .rpm on Fedora 44, the Arch package from the AppImage's Arch build. `RV_APP=gpui` packages the GPUI app, whose .deb is built on Ubuntu 24.04 |
| `scripts/package-appimage.sh` | The AppImage, built in pkgforge-dev's Arch image (`scripts/appimage-build.sh`): quick-sharun bundles every loaded library, glibc included, plus dictionaries and the emoji font. Output `dist/rocket-vibe-desktop-<version>-linux-x86_64.AppImage`. |
| `scripts/package-windows.sh <version>` | In an MSYS2 UCRT64 shell after a release build: a self-contained folder and zip (DLLs, GStreamer plugins, dictionaries, `WebView2Loader.dll`). The Inno Setup script is `data/windows/rocket-vibe.iss`. |
| `scripts/package-macos.sh <version>` | On macOS with Homebrew: `RocketVibe.app` with its libraries rewritten by dylibbundler (fails if anything still points into Homebrew), signed with `MACOS_SIGN_IDENTITY` or ad hoc, in a DMG. |
| `scripts/check-appimage.sh`, `scripts/check-package-linux.sh`, `scripts/check-package-windows.ps1`, `scripts/check-package-macos.sh` | Try a package on a CI machine without a server: it starts, plays audio and video, opens the call window and the player, soaks, starts at login. |
| `scripts/install.sh` | End-user Linux install, no root: downloads the newest `desktop-v*` release's AppImage and its `.minisig`, installs it to `~/.local/bin/rocket-vibe.AppImage` only when the prehashed minisign signature verifies against the pinned release key (with `minisign`, else OpenSSL 3: BLAKE2b-512, then Ed25519 over the hash and over the trusted comment; with neither it refuses unless given `--insecure-skip-verify`), adds a launcher entry, icons and the link handler; `--uninstall` removes them but keeps accounts and messages in `~/.config/rocket-vibe-rs` and `~/.local/share/rocket-vibe-rs`. |
| `node scripts/generate-emojis.mjs [emoji-toolkit dir]` | Regenerates `crates/rv-provider/data/emojis.tsv`. |

For constrained Windows Docker worktree builds, build.sh passes through
CARGO_BUILD_JOBS (2 when unset) and the optional CARGO_INCREMENTAL. CARGO_BUILD_JOBS=1
CARGO_INCREMENTAL=0 limits peak concurrency and avoids large incremental graphs on
bind-mounted storage. RV_BUILD_TARGET_DIR (also read by smoke.sh) optionally binds an
absolute host cache directory at the container's usual target path, preserving
all four gates. This keeps large artifacts off a nearly full worktree drive;
with it set, the host executable lives under that cache rather than target/.

The SwiftUI app (`apps/desktop/macos/`): `scripts/generate.sh` builds rv-ffi and writes the Swift bindings and C header (gitignored) and prints the library dir; then `swift build`, `swift test`, `swift run rv-rooms`. `scripts/check-linux.sh` builds and tests every non-AppKit target in the `swift:6.1-noble` container. `scripts/package.sh <version>` makes the signed `rocket-vibe SwiftUI.app` and its DMG.

Runtime files: config in `~/.config/rocket-vibe-rs`, data in `~/.local/share/rocket-vibe-rs`, cache (including `crash.log`) in `~/.cache/rocket-vibe-rs`; on Windows the log is `%LOCALAPPDATA%\rocket-vibe-rs\rocket-vibe.log`.

## CI (`.github/workflows/`)

Each workflow runs only when its app's files, `scripts/version.mjs` or the workflow itself change. A push or PR only checks; packages are built on a release tag or a manual `workflow_dispatch`.

Build caches are saved by pushes to `master` only and restored everywhere: a branch or tag can read its own caches and the default branch's, nothing else, and the repository's 10 GB of Actions cache evicts the least recently used entries first ([DEC-20261218-49c98c](decisions/DEC-20261218-49c98c-ci-caches-saved-from-master-only.md)). Rust caches go through `Swatinem/rust-cache` (keyed on the toolchain and lockfiles; the repository's own crates are pruned and rebuilt on every run). The full tier (dispatched runs, nightly or before a release) saves no Rust cache: its cargo trees were evicted before the next nightly could reuse them. Only its Docker image layers are cached (`docker/build-push-action`'s `cache-to`, from `master`). The server's debug build shares one cache (`shared-key: vibez`), which only the first `test` shard saves, and one matrix leg writes each Docker image cache. MSYS2 packages are not cached: restoring them took as long as downloading them. CI builds with `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=0`. Release-only jobs (packages on a tag) cache nothing.

| Workflow | Triggers | Always | Tag or dispatch only |
|---|---|---|---|
| `mobile.yml` | pushes to `master`, tags `mobile-v*`, PRs, dispatch | `check`: version check, `npm ci`, `tsc --noEmit`, `npm run lint`, `npm test` | `testflight` (a tag, or a dispatch with `testflight`, which then skips `android`): the signed iPhone app sent to [TestFlight](../docs/DEV.md#testflight); `android`: SDK pieces, `google-services.json` and keystore from secrets, `expo prebuild`, `./gradlew assembleRelease -PreactNativeArchitectures=arm64-v8a`, `apksigner verify`, artifact `rocket-vibe-mobile-<v>.apk`; `release` on a tag |
| `mobile-ios.yml` | PRs and pushes to `master` touching iOS modules, shared Rust engines, module config, plugins, patches, mobile manifests, iOS scripts or the workflow, plus dispatch | On `macos-26`, generate Swift bindings, prebuild, compile in Release and exercise native modules in an iPhone simulator. Upload logs and a screenshot when available. | |
| `desktop.yml` | pushes to `master` touching `apps/desktop` or the shared crates `rv-core` builds from (`rv-client`, `rv-crypto`, `rv-protocol`, `rv-call`, `rv-canvas` and the providers), tags `desktop-v*`, PRs, dispatch | `version`; in `fedora:44`, `lint` (fmt, clippy `-D warnings`) beside `linux` (`cargo nextest run --workspace`, then the doc tests) | release build and `.rpm` (`scripts/package-linux.sh`); `deb` (the app built in `debian:13`, `scripts/deb-build.sh`); `appimage` (also the Arch package, from the same Arch build) and `appimage-smoke` (the AppImage on `ubuntu:22.04` with no GTK: gallery, 3 media must play); `packages-install` (each package installed by `apt` on Debian 13 and Ubuntu 26.04, `dnf` on Fedora 44, `pacman` on Arch, verified, every library resolved, the voice sidecar run); `windows` (rv-core tests, release build, zip, Inno Setup installer, then an install, launch, background start, autostart, gallery, call window, player and soak round trip, and uninstall); `macos` (rv-core tests, release build, signing, notarization, Gatekeeper check, then the bundle started with Homebrew moved aside); `macos-swiftui` (calls `desktop-swiftui.yml`); `release` on a tag. On a tag, `version` looks for a successful dispatch run (the release's, on master) built from the same desktop sources (the git trees of `apps/desktop`, `crates`, `scripts` and the `desktop*.yml` workflows, so a run on a later commit that only touched other apps still counts) whose packages have not expired: when one exists every build job is skipped and `release` publishes that run's artifacts, otherwise the tag builds everything |
| `desktop-swiftui.yml` | PRs and pushes to `master` touching `macos/`, `rv-ffi` or itself; `workflow_call`; dispatch | On `macos-15`: generate bindings, `swift build`, `swift test`, `swift run rv-rooms`, sign, package, notarize, start the app (login, gallery, 45 s soak, scroll benchmark reported as a trend) | |
| `desktop-gpui.yml` | PRs and pushes to `master` touching `rv-gpui`, `rv-desktop`, `rv-native`, the desktop `Cargo.lock` or itself; dispatch | On `windows-2025` (MSYS2 UCRT64) and `macos-15`: builds and tests the GPUI app. By dispatch also its AppImage, Windows and macOS packages, each tried, as artifacts only |
| `server-release.yml` | tags `vibez-v*`, dispatch (the release's run on master publishes nothing) | The server gate (`apps/server/scripts/check.sh` with PostgreSQL), version, tag and changelog agreement | One Docker build (`apps/server/Dockerfile`): its binary as `vibez-X.Y.Z-linux-x86_64.tar.gz` with `SHA256SUMS`; on a tag only, that image pushed to `ghcr.io/marcdownhq/vibez` as `X.Y.Z` and `latest`, and the release with the changelog section, which names the image |
| `server-image.yml` | dispatch only, input `tag` (`vibez-vX.Y.Z`) and `latest` | | Builds `apps/server/Dockerfile` at that tag and pushes `ghcr.io/marcdownhq/vibez:X.Y.Z` (and `latest`) with the workflow token: backfills or republishes a version the release flow did not push |
| `web-client.yml` | pushes to `master` matching source paths, PRs, dispatch | `assets`: format, Node tests, build and committed assets (the WASM checked against its recorded source digest); on dispatch, `server` (the `vibez` debug binary) and `browser` (two shards, `e2ee` and the rest): isolated PostgreSQL/SMTP/LiveKit and the browser suites. The server's fmt, clippy and tests are `native-server.yml`'s | Nothing: the web client ships inside the server binary, released by `server-release.yml` |
| `web-crypto.yml` | pushes to `master` touching the WASM's source digest inputs (the crypto crates, `rv-protocol`, `rv-crypto-web`, the Fedora Dockerfile) or the committed WASM; PRs; dispatch | `npm run crypto:build` in Docker, then the committed `apps/web/src/crypto/wasm` must be unchanged | |
| `desktop-voice.yml` | pushes to `master` touching `apps/desktop/voice`, `rv-voice-protocol` or itself; PRs; `workflow_call` (from `desktop.yml` when it packages); dispatch | Builds the `rv-voice` sidecar on Linux, Windows and macOS and uploads it | |
| `native-server.yml` | pushes to `master` touching the server, the web client's `dist` (embedded in the server), `crates/`, the mobile code the server tests drive, `packages/`, `docs/protocol` or the native scripts; PRs; dispatch | `native-crypto` (`rv-crypto` and its mobile bridge on Linux); `lint` (fmt, clippy, the protocol schema and the generated native protocol and emoji files); `test` (the root workspace through `cargo nextest` in two partitions, with PostgreSQL) | `rv-crypto` on Windows and macOS and its HTTP bench; `server-binary` (debug, Argon2 optimised) for the pilots, each wrapping it in `apps/server/docker/Dockerfile.native`: `native-desktop` (three legs: the GTK widget tests, the core pilots, the second-factor pilots), `native-swift-models`; `rv-core` and `rv-native` on Windows |
| `native-crypto-android.yml` | pushes to `master` touching `crates/rv-crypto*`, `rv-protocol` or the mobile crypto module; PRs; dispatch | The native crypto library on Android with the keystore, the instrumentation built for the emulator's x86_64 only and the arm64 library compiled in a parallel job (`android-arm64`) | |
| `cargo-locks.yml` | pushes to `master` touching a `Cargo.toml`, a `Cargo.lock`, the script or itself; PRs; dispatch | `node scripts/cargo-locks.mjs`: every lock agrees on each crate line | |

Path filters do not apply to tag pushes, so a release tag always builds. Maestro and the desktop e2e scripts need a live server and do not run in CI.

## Versions and changelogs

- `node scripts/version.mjs mobile|desktop|vibez [--tag <tag>]` prints the version. For mobile it fails unless `package.json` equals `app.json` and `android.versionCode == major*10000 + minor*100 + patch` (so each release installs over the last); for desktop it reads `[workspace.package] version`; vibez (the server, whose version also covers the web client compiled into it: `apps/web/package.json` has no version) reads `apps/server/Cargo.toml` and requires the root `Cargo.lock`'s `vibez` entry to match. With `--tag` the tag must be exactly `<app>-v<version>`.
- `node scripts/changelog.mjs mobile|desktop|vibez <version>` prints that version's section of `apps/<app>/CHANGELOG.md` (Keep a Changelog; `apps/server/CHANGELOG.md` for vibez, its web client entries included) and fails if it is missing or empty.
- Every user-visible change goes under `## [Unreleased]` in that app's changelog, in English.
- **Rust locks.** The Rust code has seven workspaces, each with its `Cargo.lock`: the root (server, `rv-protocol`, `rv-client`, `rv-crypto-public`), `apps/desktop`, `apps/desktop/voice`, `crates/rv-crypto`, `crates/rv-crypto-mobile`, `crates/rv-crypto-web` and `crates/rv-voice-mobile`. Within one semver-compatible line (`1.x`, `0.29.x`) a crate must resolve to the same version in all of them: `node scripts/cargo-locks.mjs` checks it (CI, `cargo-locks.yml`), and after a `cargo update` anywhere `node scripts/cargo-locks.mjs --sync` raises every lagging lock to the newest version already in use, then all the changed locks are committed together.

## Release flow

1. Move the unreleased section under `## [X.Y.Z] - <date>` and update the compare links.
2. Bump the version: mobile in `app.json` (`version` and `android.versionCode`) and `package.json`; desktop in `Cargo.toml`, and refresh `Cargo.lock` (CI builds with `--locked`); vibez in `apps/server/Cargo.toml` and the root `Cargo.lock`, with the embedded web bundle (`apps/web/dist`) rebuilt and committed if the web client changed.

   Desktop includes all five crates inheriting the workspace version, including `rv-voice-protocol`. Its path dependency in `apps/desktop/voice/Cargo.lock` must match too: the separate sidecar workflow builds with `--locked` and is required by every desktop release package.
3. Commit, merge to `master`, push a tag `mobile-vX.Y.Z`, `desktop-vX.Y.Z` or `vibez-vX.Y.Z`.
4. The workflow checks tag against version and the changelog section first, builds every package, then `softprops/action-gh-release` creates "Mobile X.Y.Z" (the APK) or "Desktop X.Y.Z" (`.deb`, `.rpm`, the Arch `.pkg.tar.zst`, `.AppImage`, `.zip`, `-setup.exe`, the GTK and SwiftUI `.dmg`, their `SHA256SUMS`, every file with its `.minisig`) with the changelog section as notes; `server-release.yml` creates the Vibez release itself (`gh release create`: the `vibez-X.Y.Z-linux-x86_64.tar.gz` archive and `SHA256SUMS`, the notes naming the image).

The desktop app updates itself from these GitHub releases, see [features/desktop-updates.md](features/desktop-updates.md). The server's releases (`vibez-v*`; before the rename, `server-v*` from 0.2.0 on 2026-10-09, and the web client had its own `web-v*` until 0.6.0) are what every app's administration Dashboard compares the server's version with, taking the newest `vibez-v` release ([features/administration.md](features/administration.md)). A Vibez release carries the web client embedded at its commit, under the same version: there is no separate web package. Existing binaries keep the web client they were built with; deploying a newer one means deploying the matching `vibez` binary or image. The browser uses the serving API origin over HTTPS.

## Secrets

Nothing secret is committed. Gitignored at the root and in `apps/mobile`: `.env`, `.env.local`, `google-services.json`, `GoogleService-Info.plist`, `*-service-account*.json`, `*firebase-adminsdk*.json`, plus `*.keystore`, `*.apk`, `*.aab` in mobile.

| Secret | Local home | CI secret |
|---|---|---|
| Test server admin password and `ROOT_URL` | `docker/.env` (`chmod 600`) | none |
| Firebase Android config | `~/.config/rocket-vibe/firebase-rocketvibe-1e913/google-services.json`, copied to `apps/mobile/`; the servers' `service-account.json` is beside it | `GOOGLE_SERVICES_JSON` |
| Apple push key | `~/.config/rocket-vibe/AuthKey_*.p8`, also in the Firebase project; `vibez-apns.json` beside it is the server's `VIBEZ_APNS_CONFIG_FILE` | none |
| Firebase iOS config | the same folder's `GoogleService-Info.plist`, copied to `apps/mobile/` | `GOOGLE_SERVICE_INFO_PLIST` (raw plist). TestFlight needs it; the simulator uses a placeholder if absent. |
| Android release key | `~/.config/rocket-vibe/release.keystore` and `signature.env` (`RV_KEYSTORE`, `RV_KEYSTORE_PASSWORD`, `RV_KEY_ALIAS`, `RV_KEY_PASSWORD`) | `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD` (used for both passwords, alias `rocket-vibe`) |
| Apple Developer ID certificate | `~/.config/rocket-vibe/apple/` | `MACOS_CERTIFICATE_P12`, `MACOS_CERTIFICATE_PASSWORD` |
| Apple Distribution certificate (TestFlight) | `~/.config/rocket-vibe/apple/ios-distribution.*` | `IOS_DISTRIBUTION_P12`, `IOS_DISTRIBUTION_PASSWORD` |
| App Store Connect API key (notarization, TestFlight) | `~/.config/rocket-vibe/apple/` | `APPLE_API_KEY_P8`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER_ID` |
| Firebase service account (server side) | pasted into the server setting `Push_google_api_credentials` | none |

The mobile Android job fails loudly without its two secrets. Without the Apple secrets, the macOS jobs sign ad hoc and skip notarization. The release keystore and the Apple certificate's private key cannot be recovered: losing the keystore means no update installs over existing APKs. Desktop session tokens live in the system keychain (Secret Service on Linux), mobile ones in `expo-secure-store`.

## Sources

- [`apps/mobile/scripts/env.sh`](../apps/mobile/scripts/env.sh)
- [`docker/compose.yml`](../docker/compose.yml)
- [`docker/.env.example`](../docker/.env.example)
- [`docker/patch-push.mjs`](../docker/patch-push.mjs)
- [`scripts/seed.mjs`](../scripts/seed.mjs)
- [`scripts/emojis-seed.mjs`](../scripts/emojis-seed.mjs)
- [`scripts/spike-ddp.mjs`](../scripts/spike-ddp.mjs)
- [`scripts/version.mjs`](../scripts/version.mjs)
- [`scripts/changelog.mjs`](../scripts/changelog.mjs)
- [`apps/web/README.md`](../apps/web/README.md)
- [`apps/web/package.json`](../apps/web/package.json)
- [`apps/web/package-lock.json`](../apps/web/package-lock.json)
- [`apps/server/CHANGELOG.md`](../apps/server/CHANGELOG.md)
- [`.github/workflows/web-client.yml`](../.github/workflows/web-client.yml)
- [`.github/workflows/web-crypto.yml`](../.github/workflows/web-crypto.yml)
- [`.github/workflows/server-release.yml`](../.github/workflows/server-release.yml)
- [`.github/workflows/server-image.yml`](../.github/workflows/server-image.yml)
- [`apps/server/docker/Dockerfile.native`](../apps/server/docker/Dockerfile.native)
- [`apps/mobile/package.json`](../apps/mobile/package.json)
- [`apps/mobile/app.json`](../apps/mobile/app.json)
- [`apps/mobile/.gitignore`](../apps/mobile/.gitignore)
- [`apps/mobile/plugins/with-signature-release.js`](../apps/mobile/plugins/with-signature-release.js)
- [`apps/desktop/scripts/build.sh`](../apps/desktop/scripts/build.sh)
- [`apps/desktop/scripts/install-desktop.sh`](../apps/desktop/scripts/install-desktop.sh)
- [`apps/desktop/scripts/install.sh`](../apps/desktop/scripts/install.sh)
- [`apps/desktop/scripts/package-appimage.sh`](../apps/desktop/scripts/package-appimage.sh)
- [`apps/desktop/scripts/package-linux.sh`](../apps/desktop/scripts/package-linux.sh)
- [`apps/desktop/packaging/nfpm.yaml`](../apps/desktop/packaging/nfpm.yaml)
- [`apps/desktop/scripts/appimage-build.sh`](../apps/desktop/scripts/appimage-build.sh)
- [`apps/desktop/scripts/package-windows.sh`](../apps/desktop/scripts/package-windows.sh)
- [`apps/desktop/scripts/package-macos.sh`](../apps/desktop/scripts/package-macos.sh)
- [`apps/desktop/scripts/generate-emojis.mjs`](../apps/desktop/scripts/generate-emojis.mjs)
- [`apps/desktop/data/windows/rocket-vibe.iss`](../apps/desktop/data/windows/rocket-vibe.iss)
- [`apps/desktop/macos/scripts/generate.sh`](../apps/desktop/macos/scripts/generate.sh)
- [`apps/desktop/macos/scripts/check-linux.sh`](../apps/desktop/macos/scripts/check-linux.sh)
- [`apps/desktop/macos/scripts/package.sh`](../apps/desktop/macos/scripts/package.sh)
- [`apps/mobile/CHANGELOG.md`](../apps/mobile/CHANGELOG.md)
- [`apps/desktop/CHANGELOG.md`](../apps/desktop/CHANGELOG.md)
- [`.github/workflows/mobile.yml`](../.github/workflows/mobile.yml)
- [`.github/workflows/mobile-ios.yml`](../.github/workflows/mobile-ios.yml)
- [`apps/mobile/scripts/ios-placeholder-google-services.mjs`](../apps/mobile/scripts/ios-placeholder-google-services.mjs)
- [`.github/workflows/desktop.yml`](../.github/workflows/desktop.yml)
- [`.github/workflows/desktop-swiftui.yml`](../.github/workflows/desktop-swiftui.yml)
- [`.github/workflows/desktop-gpui.yml`](../.github/workflows/desktop-gpui.yml)
- [`.gitignore`](../.gitignore)
- [`docs/DEV.md`](../docs/DEV.md)
- [`docs/PUSH.md`](../docs/PUSH.md)
