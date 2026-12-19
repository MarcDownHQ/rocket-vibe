# DEC-20261219-112dda CI pins every action and release builds never read a cache

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the security scan to be fixed (2026-12-19); the implementing agent chose the remediations.

**When** 2026-12-19

**What** Every `uses:` in the workflows names a full commit SHA with its release tag in a trailing comment, and container images carry a digest. Shell steps read the ref from `GITHUB_REF_TYPE` and `GITHUB_REF_NAME`, never from an expanded `${{ github.ref_* }}` expression. A build triggered by a tag reads no cache: rust-cache and actions/cache run with `lookup-only` on tags, sccache is not wired in on tags, setup-node runs with its package-manager cache off, and the Vibez release has no cache step.

**Why** A moved or compromised tag would otherwise change what CI runs; a crafted tag or branch name expanded into a script runs as code; and a release that restores a cache can ship whatever a poisoned entry put there. The shared baseline's weekly scan (zizmor at high severity) fails on any of these. zizmor cannot see that the sccache wiring step is skipped on tags, so the sccache-action step carries an inline `zizmor: ignore[cache-poisoning]`.

**Where** `.github/workflows/canaries.yml` `.github/workflows/cargo-locks.yml` `.github/workflows/desktop-swiftui.yml` `.github/workflows/desktop-voice.yml` `.github/workflows/desktop-whatsapp.yml` `.github/workflows/desktop.yml` `.github/workflows/inventory.yml` `.github/workflows/mobile-ios.yml` `.github/workflows/mobile.yml` `.github/workflows/native-crypto-android.yml` `.github/workflows/native-server.yml` `.github/workflows/notification-cards.yml` `.github/workflows/providers.yml` `.github/workflows/rv-signal.yml` `.github/workflows/rv-whatsapp.yml` `.github/workflows/server-image.yml` `.github/workflows/server-release.yml` `.github/workflows/web-client.yml` `.github/workflows/web-crypto.yml` `.github/workflows/website.yml` 

**Tests** `.repo/scan` runs zizmor and actionlint over the workflows; both reported nothing on 2026-12-19.

**Evidence** zizmor 1.33.1 audits unpinned-uses, unpinned-images, template-injection and cache-poisoning.

**Revisit** When a pinned action needs a newer release: bump the SHA and the tag comment together. Nothing updates the pins automatically.
