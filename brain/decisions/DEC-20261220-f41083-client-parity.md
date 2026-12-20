# DEC-20261220-f41083 Inline media, Vibez mentions and kMeet window parity

**Kind** Rule

**Status** active

**Who** The maintainer requested equivalent attachment previews, mention search, call cancellation and X card coverage. The implementing agent chose the renderers, window tracking and test fixtures.

**When** 2026-12-20

**What** Keep the existing size limits and authenticated file path. Render a video poster without a persistent player and start inline playback on demand. Render the first PDF page with Android PdfRenderer, PDFKit, Windows.Data.Pdf or a same-origin PDF.js worker. Keep the existing file actions available if rendering fails. Desktop Vibez rooms combine recent authors with a delayed directory query. Track kMeet windows and give ordinary browser users an explicit Hang up control. Verify server-supplied X cards in an isolated browser.

**Why** Unknown and large files should wait for a click. A player per message wastes resources. The browser has no standard API for drawing a PDF page, and embedded documents are disabled by the server policy. A shared browser can hand off a tab and exit immediately, so only a dedicated process or application window represents the call lifetime.

**Where** `apps/desktop/crates/rv-core/src/i18n.rs` `apps/desktop/crates/rv-core/src/native.rs` `apps/desktop/crates/rv-core/src/native/store.rs` `apps/desktop/crates/rv-ffi/src/native_emojis.rs` `apps/desktop/crates/rv-ffi/src/writing.rs` `apps/desktop/crates/rv-gtk/src/call_window.rs` `apps/desktop/crates/rv-gtk/src/chat.rs` `apps/desktop/crates/rv-gtk/src/composer.rs` `apps/desktop/crates/rv-gtk/src/pdf-page.ps1` `apps/desktop/crates/rv-gtk/src/previews.rs` `apps/desktop/crates/rv-native/src/lib.rs` `apps/desktop/crates/rv-native/src/macos_call.rs` `apps/desktop/crates/rv-native/src/windows_call.rs` `apps/desktop/macos/Sources/RocketVibe/Composer.swift` `apps/desktop/macos/Sources/RocketVibe/RoomView.swift` `apps/mobile/modules/video-compressor/android/src/main/java/com/rocketvibe/videocompressor/VideoCompressorModule.kt` `apps/mobile/modules/video-compressor/index.ts` `apps/mobile/modules/video-compressor/ios/VideoCompressorModule.swift` `apps/mobile/ui/messageRow.tsx` `apps/mobile/ui/pdfCard.tsx` `apps/mobile/ui/videoPlayer.tsx` `apps/web/package-lock.json` `apps/web/package.json` `apps/web/scripts/licenses.mjs` `apps/web/src/extra.css` `apps/web/src/pdf-preview.ts` `apps/web/src/third-party.generated.ts` `apps/web/src/ui/messages.tsx` `crates/rv-client/src/lib.rs` `docs/protocol/rocketchat-inventory.json` `apps/web/dist/**` `docs/protocol/rocketchat-inventory.md`

**Tests** `apps/desktop/crates/rv-core/src/native/store.rs` `apps/web/tests/cards.mjs` `apps/web/tests/card-fixture.jsx` `apps/mobile/lib/inlineMedia.test.ts`

**Evidence** Local Chromium rendered a generated PDF, rejected automatic downloads of oversized and unreadable private files, and displayed X metadata and fallback links offline. An Android emulator rendered two PDF pages and a video poster from local fixtures, rejected an invalid page, switched pages by swipe played the MP4 inline and entered fullscreen. The filename uses a theme background so it stays legible over dark frames.

**Revisit** Exercise the Windows renderer, Apple media playback and live multi-device kMeet handoff on their target platforms. A mobile client must rebuild to load the updated native bridge.
