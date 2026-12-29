# DEC-20261218-f3dbd7 The desktop app carries its own icon and resources

**Kind** Rule

**Status** active

**Who** unknown, implemented in 640576f5d and b28a2a096.

**When** 2026-09-29

**What** The app icon is compiled into the binary (and, on Windows, into the executable by `build.rs`), and every other resource a package carries (dictionaries, emoji font, GStreamer data) is looked up in one list of places beside the binary: the Windows folder's `share`, the macOS bundle's `Resources/share`, the AppImage's `share`.

**Why** The app must look and work the same whether it is installed, unpacked from an archive or run from the build tree; Explorer and the taskbar read the icon from the executable only.

**Where** `apps/desktop/crates/rv-gtk/src/icon.rs` `apps/desktop/crates/rv-gtk/build.rs` `apps/desktop/crates/rv-desktop/src/bundle.rs`

**Tests** `.github/workflows/desktop.yml`

**Evidence** Commits 640576f5d (2026-09-29, the app icon everywhere) and b28a2a096 (2026-09-29, one list of the places a package keeps its data). No dedicated test; the desktop workflow builds and packages every platform.

**Revisit** If a package format puts its data somewhere this list does not name.
