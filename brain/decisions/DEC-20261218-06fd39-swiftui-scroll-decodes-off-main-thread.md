# DEC-20261218-06fd39 SwiftUI rows decode pictures off the main thread and a scroll bench guards it

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent in 30e00dd4f and a0a79cf66.

**When** 2026-09-29

**What** The SwiftUI timeline decodes photos, emoji and uploads off the main thread at the size they are drawn and keeps them, so a row scrolled back into view finds its picture ready, and rows skip messages that did not change; the gallery smoke draws the real rows from sample messages without a server for CI's screenshots, can churn them and the dock badge for a soak, and times a long room scrolled up and down one step per display frame.

**Why** Decoding whole files on the main thread while the list moved made the SwiftUI timeline stutter; a measured scroll keeps the regression visible without a Mac at hand.

**Where** `apps/desktop/macos/Sources/RocketVibe/Pictures.swift#Pictures` `apps/desktop/macos/Sources/RocketVibe/Gallery.swift#SmokeGallery` `apps/desktop/macos/Sources/RocketVibe/ScrollBench.swift#ScrollBench`

**Tests** `.github/workflows/desktop-swiftui.yml` runs the gallery, the soak and the scroll bench on macOS

**Evidence** Commits 0693123fc (gallery, 2026-09-29), 30e00dd4f (off-main decoding, skipped rows, 2026-09-29), a0a79cf66 (scroll bench, 2026-09-29), 7e98bda15 (benchmark numbers in the docs, 2026-09-30).

**Revisit** If the timeline moves to a lazy view that decodes on its own, or the bench shows no difference without the cache.
