# DEC-20261218-53a1d9 The Linux desktop entry is D-Bus activatable as com.rocketvibe.app

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (5006a2cbe, abd21dbdd).

**When** 2026-10-03

**What** The desktop app installs as `com.rocketvibe.app`: a desktop entry with `DBusActivatable=true` that handles `x-scheme-handler/rocketvibe`, a D-Bus service file that starts `rocket-vibe --gapplication-service`, and hicolor icons from 32 to 512 px; a notification click may start the app through that service before any window or account exists, and a foreign account scope is then refused.

**Why** The desktop routes notification actions and `rocketvibe://` links by application id, so an action on a notification of a closed app reaches it only through D-Bus activation (persisted and resumed since abd21dbdd); an activation that arrives before accounts load must not open a room of an account it cannot prove.

**Where** `apps/desktop/data/com.rocketvibe.app.desktop` `apps/desktop/data/com.rocketvibe.app.service` `apps/desktop/data/icons/hicolor/**` `apps/desktop/scripts/install-desktop.sh`

**Tests** `apps/desktop/scripts/check-notification-activation.sh` (real D-Bus service launch in disposable XDG dirs) run by `.github/workflows/native-server.yml`

**Evidence** Desktop entry and install script 5006a2cbe (2026-09-24); D-Bus service and activation check abd21dbdd (2026-10-03). Who asked for it is not recorded.

**Revisit** If the app ships as a Flatpak, whose portal routes activation itself.
