# DEC-20261218-49c98c CI caches are saved from master only

**Kind** Rule

**Status** active

**Who** Implementing agents chose the cache layout; the maintainer decided to stay within GitHub's free 10 GB (2026-10-25).

**When** 2026-10-24

**What** Rust and build caches are saved only by pushes to `master`, keyed on what they hold (toolchain, lockfiles, Docker toolchain image), never on the commit sha; release-only jobs and the dispatched full tier cache nothing but Docker image layers, Docker-built Cargo caches are pruned to dependency artifacts, the Android instrumentation job keeps no Gradle cache, and sccache runs only in desktop `linux`, SwiftUI and the iOS simulator job, writing on master pushes only (`SCCACHE_GHA_RW_MODE=READ_ONLY` elsewhere). The iOS job also keeps the pods' C, C++ and Objective-C objects in ccache, keyed on the Xcode build and the mobile lockfile. One matrix leg writes each Docker image cache, MSYS2 packages are not cached, and jobs installing the mobile dependencies share one npm key.

**Why** The repository repeatedly exceeded the 10 GB Actions cap (13 GB on 2026-10-24, 13.7 GB on 2026-12-07, 2 GB of unread sccache from a release branch on 2026-12-10), evicting useful entries so most Rust jobs compiled from scratch; branch and tag caches cannot be restored by other refs, and sccache only pays off where the repository's own crates are rebuilt on every run. At 11 GB on 2026-12-22, three legs had each stored their own 630 MB build of the same Fedora layer, the notification cards job stored 1 GB of debug `target` it never got to restore, and the iOS job, the longest of all, cached no compilation.

**Where** `.github/workflows/desktop.yml` `.github/workflows/desktop-swiftui.yml` `.github/workflows/desktop-voice.yml` `.github/workflows/native-server.yml` `.github/workflows/native-crypto-android.yml` `.github/workflows/rv-signal.yml` `.github/workflows/rv-whatsapp.yml` `.github/workflows/web-client.yml` `.github/workflows/server-release.yml` `.github/workflows/mobile-ios.yml` `.github/workflows/notification-cards.yml` `.github/workflows/providers.yml` `.github/workflows/inventory.yml`

**Tests** `.github/workflows/desktop.yml`

**Evidence** Moved from brain/decisions.md, section 'CI caches are saved from master only (2026-10-24)', with later paragraphs dated 2026-10-25, 2026-12-07 and 2026-12-10. Extended on 2026-12-22 by the CI latency audit. Commits 8e3f6cfdb, 9ed77af74. No dedicated test; the workflows are the rule.

**Revisit** When the repository's Actions cache approaches 10 GB again, or GitHub changes its cache cap or restore scoping.
