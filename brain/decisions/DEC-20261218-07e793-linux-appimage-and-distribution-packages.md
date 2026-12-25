# DEC-20261218-07e793 Linux ships an AppImage and distribution packages

**Kind** Rule

**Status** active

**Who** The maintainer decided, comparing the release with two of their other projects.

**When** 2026-12-09

**What** Linux releases ship the AppImage plus a .deb (built on Ubuntu 24.04, for later ones and Debian 13), an .rpm (Fedora 44) and an Arch package (Arch) through `packaging/nfpm.yaml`, no tarball; the updater never writes a package manager's files but opens the next .deb or .rpm in the system installer and points an Arch install to the release page; `SHA256SUMS` is signed with the same minisign key as every asset.

**Why** The tarball needed a C library as recent as the Fedora image that built it and left the system to supply the right libraries; each package built on its own distribution matches its libraries and names; one signing key avoids a separate GPG key.

**Where** `apps/desktop/packaging/nfpm.yaml` `apps/desktop/crates/rv-core/src/update.rs#LinuxInstall` `.github/workflows/desktop.yml` `apps/desktop/scripts/package-linux.sh` `apps/desktop/scripts/package-build.sh` `apps/desktop/scripts/check-package-linux.sh` `apps/desktop/scripts/package-appimage.sh` `apps/desktop/scripts/appimage-build.sh`

**Tests** `apps/desktop/crates/rv-core/src/update.rs` `.github/workflows/desktop.yml`

**Evidence** Moved from brain/decisions.md, section 'Linux ships an AppImage and distribution packages, not a tarball (2026-12-09)'. Commit 4d1c515d5.

**Revisit** If a target distribution's WebKitGTK or GStreamer falls behind what the app needs, or Flatpak is requested.
