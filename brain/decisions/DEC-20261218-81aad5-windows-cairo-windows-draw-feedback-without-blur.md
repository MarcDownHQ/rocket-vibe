# DEC-20261218-81aad5 Windows windows on the Cairo renderer draw voice and button feedback without blur

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent in f3ab699de.

**When** 2026-10-12

**What** Every GTK window that shows voice tiles or styled buttons calls `style::watch_window`, which checks the renderer after realization and gives only Windows windows on `GskCairoRenderer` the `windows-cairo-shadows` class, whose scoped CSS keeps speaking borders, rings and button feedback with zero blur; the normal stylesheet and GL or Vulkan selection are unchanged.

**Why** GTK 4.24's Cairo blur path turns a failed Win32 A8 `CreateDIBSection` surface into a null context and crashes; the native call window lacked the watch until 2026-12-09 and crashed during calls.

**Where** `apps/desktop/crates/rv-gtk/src/style.rs#watch_window` `apps/desktop/crates/rv-gtk/src/style.rs#apply_windows_cairo_shadows`

**Tests** `apps/desktop/scripts/windows-cairo-shadow-proof.py` patches only its own Cairo import to refuse A8 surfaces and requires finite zero-blur feedback on the installed Windows build, run by `.github/workflows/desktop.yml`; `apps/desktop/crates/rv-gtk/src/tests/windows_cairo.rs`

**Evidence** Commit f3ab699de (2026-10-12, "prevent Cairo navigation crashes"); `brain/architecture/desktop-gtk.md` Structure section records the null-context crash and the 2026-12-09 call-window fix.

**Revisit** If a GTK release fixes the Cairo blur path on Win32, drop the scoped stylesheet.
