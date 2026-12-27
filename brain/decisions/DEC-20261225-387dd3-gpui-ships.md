# DEC-20261225-387dd3 The packages carry the GPUI app, under a name without a toolkit

**Kind** Rule

**Status** active

**Who** The maintainer asked for the GPUI app to replace the GTK one. The agent chose the program's name and what an upgrade does.

**When** 2026-12-25

**What** Every desktop package (AppImage, .deb, .rpm, Arch, Windows, macOS outside SwiftUI) carries the GPUI app and none carries the GTK one. The program is `rocket-vibe`; no file, artifact or setting a person sees names the toolkit. The package names, the application ID, the desktop file, the settings and the stored messages do not change, so each package upgrades the GTK app's in place. The Windows installer removes only the files the GTK package had put there and rewrites the start at login if it was on. The crate stays `rocket-vibe-gpui` beside `rocket-vibe-gtk` while both exist.

**Why** The command outlives the toolkit: the next change of toolkit will not break shortcuts, MCP hosts or the start at login. A second application ID would have left two apps, two sign-ins and two sets of notifications.

**Where** `apps/desktop/crates/rv-gpui/Cargo.toml`; `apps/desktop/packaging/nfpm.yaml`; `apps/desktop/crates/rv-core/src/update.rs#PACKAGED_BINARY`; `apps/desktop/data/com.rocketvibe.app.desktop`; `apps/desktop/data/com.rocketvibe.app.service`; `apps/desktop/data/macos/Info.plist`; `apps/desktop/data/windows/rocket-vibe.iss`; `apps/desktop/scripts/package-linux.sh`; `apps/desktop/scripts/package-appimage.sh`; `apps/desktop/scripts/package-windows.sh`; `apps/desktop/scripts/package-macos.sh`; `apps/desktop/scripts/install-desktop.sh`; `.github/workflows/desktop.yml`; `.github/workflows/desktop-gpui.yml`; `website/src/data/site.ts`.

**Tests** `apps/desktop/scripts/check-package-linux.sh`; `apps/desktop/scripts/check-appimage.sh`; `apps/desktop/scripts/check-package-windows.ps1`; `apps/desktop/scripts/check-package-macos.sh`; `apps/desktop/scripts/check-notification-activation.sh` in `.github/workflows/native-server.yml`. The GTK and GPUI jobs each run the notification check with their own executable. The Windows test checks that a clean install leaves startup off and that an upgrade preserves an existing startup entry. The release job waits for the UI tests when building packages from source.

**Evidence** The two row-by-row comparisons of the parity page, and the window checks of [DEC-20261225-1c723b](DEC-20261225-1c723b-gpui-ui-checks.md). It carries out [DEC-20261225-4f16a7](DEC-20261225-4f16a7-gpui-desktop.md).

**Revisit** If the desktop app moves to another application ID.
