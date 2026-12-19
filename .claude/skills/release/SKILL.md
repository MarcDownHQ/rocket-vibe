---
name: release
description: Cut a rocket-vibe release of the mobile app, the desktop app, the Vibez server, or several, the whole shebang - docs sweep (each app's CHANGELOG, READMEs, brain/parity.md), version bump in the files that own it, gate, the release commits pushed to master and tested there by the full CI tier, the <app>-vX.Y.Z tag pushed on the commit that passed, then watch the GitHub workflow until the Release exists with its binaries. Use when the user says "cut a release", "release", "release desktop", "release mobile", or "the whole release shebang".
---

# Release shebang

Everything between "the code is done" and "the GitHub Release exists". There is no
release task: the tag push does the publishing (`.github/workflows/mobile.yml`,
`desktop.yml`, `server-release.yml`), so the value of this skill is getting the files right before the
tag, and watching CI after it.

Each app (mobile, desktop, vibez) has its own version, changelog and tag (`<app>-vX.Y.Z`).
vibez is the server: its version, `apps/server/CHANGELOG.md` and `vibez-v` tag also
cover the web client compiled into it, which has no version or release of its own. A
run can cut one app or several, in the same push to master.

There is no release branch: the release commits go on master, the full CI tier
runs on master, and the tag goes on the exact commit it saw green.

## 1. Pre-flight

- Which app(s)? If not given, list what each has unreleased:
  `git log --oneline <app>-v<last>..master -- apps/<app>` (vibez: `apps/server apps/web
  crates`) and its changelog's
  "Unreleased" section. An app with nothing there is not released.
- Previous version per app: `git describe --tags --abbrev=0 --match '<app>-v*' master`.
- Pick the next semver: **minor** if the section has an Added entry or a
  visible Changed, **patch** for fix-only.
- Main checkout on `master`, clean, up to date: `git pull --ff-only origin master`.
  The release commits are made there, on `master`, and stay local until the gate
  below is green.

## 2. Docs sweep (against `git diff <app>-v<last>..HEAD -- apps/<app>`)

- **`apps/<app>/CHANGELOG.md`, the unreleased section** must cover every visible
  change since the last tag. Entries are added per branch during development, so
  this is usually a completeness check against the log. Both apps use the
  English Keep a Changelog categories (Added / Changed / Fixed / Removed /
  Deprecated / Security). One entry per change, worded for a user, not a commit subject.
- **READMEs**: `apps/<app>/README.md` (features, prerequisites, scripts) and the root
  `README.md` (CI, secrets, release flow), if the release changes what they say.
- **`brain/parity.md`**: every visible change in the section has its row, with
  a status per app (Android, GTK, SwiftUI) checked in the code, and Open debt
  matches the tables. A release can ship a feature in one app only if its row
  says which apps owe it.
- **`apps/desktop/docs/FEEDBACK.md`**: tick the tester items this release fixes.
- **`brain/architecture/rocket-chat-facts.md`** / **`mattermost-facts.md`**: a server fact probed during the cycle and not yet recorded.
- **`brain/`**: every feature or subsystem the release changes is described as it
  now works (the **brain** skill's audit, scoped to the touched docs), and
  `brain/stack.md` follows any dependency or toolchain bump in the diff.
- Commit what the sweep changed, one layer per app (`brain/` as its own):
  `[master] docs(<app>): ...`, `[master] docs(brain): ...`.

## 3. Bump

Per app, one commit `[master] chore(<app>): release <x.y.z>` holding:

- **Changelog**: insert `## [<x.y.z>] - <YYYY-MM-DD>` right under the unreleased
  heading (the heading stays, empty), and fix the link references at the bottom:
  the unreleased one now compares from `<app>-v<x.y.z>`, and a new
  `[<x.y.z>]: .../compare/<app>-v<last>...<app>-v<x.y.z>` line goes under it.
  Both apps' unreleased label is `[Unreleased]`.
- **mobile**: `apps/mobile/app.json` `expo.version` and `expo.android.versionCode`
  (= major * 10000 + minor * 100 + patch), then from `apps/mobile/`:
  `npm version <x.y.z> --no-git-tag-version` (updates `package.json` and
  `package-lock.json` together).
- **desktop**: `[workspace.package] version` in `apps/desktop/Cargo.toml`, and the
  workspace crates in `apps/desktop/Cargo.lock` (`rocket-vibe-gtk`, `rv-core`,
  `rv-ffi`, `rv-native`, `rv-voice-protocol`). The voice sidecar is its own
  workspace and follows too: `version` in `apps/desktop/voice/Cargo.toml` and
  `apps/desktop/voice/screen-audio/Cargo.toml`, and the `rv-voice`,
  `rv-screen-audio` and `rv-voice-protocol` entries of `apps/desktop/voice/Cargo.lock`
  (desktop 0.11.0's tag run failed on that lock). CI builds with `--locked`, so a
  stale lock fails every job. The desktop gate below rewrites the main lock if it
  is behind; check that `git diff` of both locks touches only those versions, and
  `cargo metadata --locked` in `apps/desktop/voice` (in the build container).

- **vibez**: `[package] version` in `apps/server/Cargo.toml` and the `vibez`
  entry of the root `Cargo.lock`. The server embeds the committed `apps/web/dist`:
  if the web client changed, make sure `npm run build` in `apps/web/` left `dist/`
  committed and current. Its tag runs `server-release.yml` (gate, Docker build, the
  `vibez-<x.y.z>-linux-x86_64.tar.gz` archive, the `ghcr.io/marcdownhq/vibez` image,
  release); dispatched on master (step 4) it runs the same without publishing, so
  wait for it to be green before tagging.

Each of these commits carries `Decision: DEC-20261219-d520f4` in its body. It
names [the release bump record](../../../brain/decisions/DEC-20261219-d520f4-release-bump-files.md),
which lists every version file above, so the decision check accepts them. A
file that starts carrying a version joins this list and that record in the
same branch.

Then both scripts must agree, or CI will refuse the tag:

```bash
node scripts/version.mjs <app> --tag <app>-v<x.y.z>
node scripts/changelog.mjs <app> <x.y.z>      # prints the release notes; read them
```

## 4. Gate, push, full tier (green before the tag)

- **mobile**, from `apps/mobile/`: `npx tsc --noEmit && npm run lint && npm test`.
- **desktop**: `apps/desktop/scripts/build.sh` (fmt, clippy `-D warnings`, tests, in
  the Fedora container).

zsh: a pipe hides the exit code. Redirect to a file and test `$?`, or run under
`set -o pipefail`; never trust `| tail`.

Then push the release commits to master. Other sessions push there too: if the
push is rejected, `git pull --rebase origin master` (the release commits are not
pushed yet, so rebasing them is fine) and push again; never force.

```bash
git push origin master
```

A push only runs CI's fast tier. Run the full tier on master right after the push
(the cross-process pilots, the browser conversations, the Android emulator, the
Windows and macOS legs, the server packaging) and wait for all of it to be green:

```bash
for w in native-server web-client web-crypto native-crypto-android; do
  gh workflow run "$w.yml" --ref master
done
gh workflow run desktop.yml --ref master            # desktop: packages every OS, SwiftUI included
gh workflow run server-release.yml --ref master     # vibez only: its gate and packaging, nothing published
gh run list --branch master --event workflow_dispatch --limit 10 \
  --json databaseId,workflowName,headSha,status,conclusion
```

A dispatch runs on whatever master is when it starts, so check each run's
`headSha`: they must all be the same commit, holding the release commits (another
session's push can land in between; then dispatch the odd ones again). That commit
is the one the tag goes on, even if master has moved since. The desktop tag run
publishes the dispatch run's packages instead of building them again when the
desktop sources (`apps/desktop`, `crates`, `scripts`, the `desktop*.yml` workflows)
are the same at the tagged commit, which they are when it is the dispatched one.

If a run is red, fix it on master like any other fix (its own branch, merged), push,
dispatch the full tier again, and tag the new green commit. Until the tag exists
master carries the new version number with no release; nothing reads it (the
apps' update check reads GitHub Releases).

`nightly.yml` runs the same tier on master once per new commit: a red nightly is a
regression to fix before the release, not at it.

## 5. Tag, push

```bash
git tag <app>-v<x.y.z> <sha>                # lightweight, on the green dispatched commit; one per app
git push origin <app>-v<x.y.z> [<other-app>-v<a.b.c>]
```

**At most 3 tags per push**: GitHub creates no tag event at all when a single push
carries more than three tags (the 0.13.0 run pushed four and no release workflow
started). The three apps fit in one push; if a tag event is lost anyway, start the
workflow on the tag with `gh workflow run <workflow>.yml --ref <app>-v<x.y.z>` (every
release job accepts a dispatch on a tag). The workflow is `<app>.yml`, and
`server-release.yml` for vibez.

Every commit message ends with the session's `Co-Authored-By` trailer.

## 6. Watch the release

```bash
gh run list --workflow <workflow>.yml --limit 3     # find the tag's run
gh run watch <run-id> --exit-status
gh release view <app>-v<x.y.z>
```

The desktop run builds Linux, AppImage, Windows, macOS (GTK and SwiftUI), then
the `release` job; it takes a while. Expected assets: mobile
`rocket-vibe-mobile-<x.y.z>.apk`; desktop `*.tar.gz`, `*.AppImage`, `*.zip`,
`*-setup.exe`, `*.dmg`; vibez `vibez-<x.y.z>-linux-x86_64.tar.gz` and `SHA256SUMS`
(workflow `server-release.yml`), plus the image on ghcr.io. If a job fails, read its log (`gh run view <id> --log-failed`),
fix on a new branch, and re-run the workflow on the tag rather than moving it,
unless the tag points at a broken tree, in which case ask before deleting it.

## Done when

The tag(s) are on the master commit the full tier saw green, and the GitHub Release
exists with every expected asset and the changelog section as notes.
Report the version(s) and the release URL.
