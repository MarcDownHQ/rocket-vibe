# DEC-20261222-b52c7c CI checks a branch once, through its pull request

**Kind** Rule

**Status** active

**Who** The maintainer asked for a shorter wait between a push and a mergeable pull request without weaker checks (2026-12-22); the implementing agent chose the triggers.

**When** 2026-12-22

**What** The check workflows run on `pull_request` and on pushes to `master` only, never on pushes to other branches. A workflow that checked branches through `push` alone (SwiftUI, iOS simulator, notification cards, canaries' unit tests, website) has the same path filter under `pull_request`. Tags and manual runs are unchanged, and only master writes the shared caches. `desktop.yml` also lists `rv-call` and `rv-canvas`, which `rv-core` builds from.

**Why** Every change lands through a pull request, so `push` on all branches ran each workflow twice per commit: 71 runner minutes where 36 were enough on 2026-12-20, and up to nine minutes of queueing when two pushes followed each other. The pull request run is the one to keep: it tests the merge result, not the branch alone.

**Where** `.github/workflows/canaries.yml` `.github/workflows/cargo-locks.yml` `.github/workflows/desktop-swiftui.yml` `.github/workflows/desktop-voice.yml` `.github/workflows/desktop-whatsapp.yml` `.github/workflows/desktop.yml` `.github/workflows/inventory.yml` `.github/workflows/mobile-ios.yml` `.github/workflows/mobile.yml` `.github/workflows/native-crypto-android.yml` `.github/workflows/native-server.yml` `.github/workflows/notification-cards.yml` `.github/workflows/providers.yml` `.github/workflows/rv-signal.yml` `.github/workflows/rv-whatsapp.yml` `.github/workflows/web-client.yml` `.github/workflows/web-crypto.yml` `.github/workflows/website.yml` `.github/workflows/nightly.yml`

**Tests** `.github/workflows/desktop.yml` No dedicated test; actionlint checks the syntax in `.repo/scan`.

**Evidence** Job timings of the seven pull request commits of 2026-12-20, read from the Actions API.

**Revisit** If changes land on master without a pull request again, or branches need checks before one is open: open it as a draft.
