# DEC-20261230-52e0fa Image viewer zoom

**Kind** Rule

**Status** active

**Who** The maintainer requested useful enlargement and zoom when opening chat images. The agent chose the controls, bounds and gestures.

**When** 2026-12-30

**What** Fit opened images to the available viewing area in either direction. Keep their aspect ratio, allow zoom and bounded panning, and reset when switching pictures. Desktop and web offer visible controls up to 12×. Mobile retains 5× pinch and 2.5× double tap, anchored to the gesture.

**Why** Attachment metadata can describe the thumbnail. Sizing the viewer from it or capping the picture at its native dimensions leaves small screenshots as hard to read as they were in the timeline.

**Where** `apps/desktop/crates/rv-gpui/src/viewer.rs#placed`, `apps/desktop/crates/rv-gpui/src/keys.rs#zoom`, `apps/desktop/crates/rv-gpui/src/window.rs#zoomed_by_wheel`, `apps/desktop/crates/rv-gtk/src/rows.rs#zoomable`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/macos/Sources/RocketVibe/Media.swift#ImageViewer`, `apps/desktop/macos/Sources/RocketVibeKit/ImageZoom.swift#ImageZoom`, `apps/mobile/ui/imageViewer.tsx#ImageModal`, `apps/mobile/ui/imageZoom.ts#imageOffset`, `apps/web/src/image-attachment.ts#imageZoom`, `apps/web/src/extra.css`, `apps/web/src/native-strings.generated.json`, `apps/web/dist/**`.

**Tests** `apps/desktop/crates/rv-gpui/src/viewer.rs`, `apps/desktop/macos/Tests/RocketVibeKitTests/ImageZoomTests.swift`, `apps/mobile/ui/imageZoom.test.ts`, `apps/web/tests/images.mjs`.

**Evidence** GPUI previously tested that small images kept their size. Android gallery tests on an emulator exercised pinch, double tap, drag, reset and paging.

**Revisit** If a different rendering budget or gesture conflicts require different zoom limits.
