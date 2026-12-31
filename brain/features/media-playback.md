# Media playback

How images, video and audio attachments, and YouTube, Dailymotion and Vimeo links are shown and played: inline images with a full-size viewer, players that exist only while used, and video-site cards. Mobile has no WebView outside the call screen, so its video cards open the app or browser; desktop plays them inside the card.

## Shared rules

- **Protected files.** The target server has `FileUpload_ProtectFiles` on: every `/file-upload/...` read needs `rc_uid` and `rc_token` in the query. Both apps add them **only when the URL is on the session's own origin**. An attachment URL comes from a message, so ultimately from anyone (`chat.sendMessage` accepts arbitrary attachments); an off-origin link stays bare and a protected file then fails to load, which is the right failure (mobile `protectedFileUrl` in `lib/upload.ts`, desktop `media::protected_url` in `rv-core/src/media.rs`).
- **Which image.** Rocket.Chat stores a ~480 px thumbnail in `image_url` and the original in `title_link`. Both apps show the original when `title_link` is a server path, falling back to `image_url`, so an enlarged image is not pixelated. Layout: natural width clamped (desktop 120 to 360 px, mobile 120 px to the available width), height at the original's ratio, capped (desktop 300 px, mobile 400 px) and cropped with cover; `image_dimensions` describes the thumbnail but its ratio is the original's. The viewer shows the whole image.
- **Link-preview images** (OpenGraph, oEmbed thumbnails, a link that is an image) are public URLs and load without the token.
- **Video sites.** A link is recognised by pattern in the message text (YouTube, Dailymotion, Vimeo), so a card appears even before the server described the link; its title and author come from the server's `urls[]` metadata matched by video id (YouTube through oEmbed, the others through OpenGraph). At most 3 per message. These links, and X posts ([x-posts.md](x-posts.md)), are skipped by the generic link previews so a message never carries two cards. Vimeo has no predictable thumbnail.
- **Downloads have no total.** `/file-upload/...` answers chunked, without `Content-Length`; progress uses the size in the attachment (`size`, `video_size`, `audio_size`, `image_size`). See [uploads.md](uploads.md) for downloads and saving.
- **Encrypted rooms.** The server holds only ciphertext of their files: each app downloads, decrypts locally and then shows the media as in a clear room. See [e2ee.md](e2ee.md).
- **What a file is** (all four apps, [DEC-20261219-1bf6fc](../decisions/DEC-20261219-1bf6fc-inline-file-previews-and-gallery.md)). The provider's own word first (`audio_url`, `video_url`), then a MIME that names a type (it holds a `/` and is not `octet-stream`; Rocket.Chat's `format` is a label such as `PDF`, ignored), then the extension of the title or of the link: video (mp4, m4v, mov, webm, mkv, ogv, 3gp), audio (mp3, m4a, aac, ogg, oga, opus, wav, flac, weba), PDF, text (plain, markdown, logs, CSV, JSON, YAML, source code...) or other. A Teams file arrives as `{title, title_link, type: "file"}` with no type at all: an `annexe.mp4` showed as a bare file row with Open until 2026-12-19, it now gets the video player. rv-core `FileKind::of` (GTK, SwiftUI through rv-ffi `FileType`), mobile `lib/inlineMedia.ts`, web `src/attachment-kind.ts`.
- **Previews fetched unasked only while small.** A video's first image up to 25 MiB, a PDF's first page up to 10 MiB, a text's first lines up to 256 KiB, and only when the size is known (or the file is already in the local cache on GTK and the web); past that, or with no size (most Teams files), the card waits for a click. `FileAttachment::previews_unasked`, mobile and web mirror the caps. Every fetch goes through the authenticated download each app already uses.
- **Text preview.** The first 8 lines in monospace, "Show more" unfolding up to 200 then an ellipsis line, "Show less"; a UTF-8 BOM dropped, CRLF and lone CR made LF, tabs as 4 spaces, a line cut at 1000 characters; a NUL in the first 8 KiB means binary and no preview. rv-core `content::text_preview`, mobile `lib/inlineMedia.ts`, web `src/text-preview.ts`.
- **Galleries.** Two or more of a message's own pictures (an upload, or an image linking to itself or nowhere, without a caption; not a link preview, not a Teams document thumbnail) show as one block where the first was: two side by side, three as one tall beside two, four and more as a 2x2 grid whose last tile is veiled with "+N", 360 px wide (mobile: the room's width up to 360) with 4 px gaps, cells square for two and 4:3 otherwise. Teams' pasted `<img>` images are plain attachments, so they group too instead of stacking full size. A tile opens the viewer at that picture, which goes through all the message's pictures (arrows and Left / Right on desktop and web, a swipe on mobile) with an "i / n" label. rv-core `media::split_gallery` and `media::gallery` (GTK, SwiftUI through rv-ffi `galleryLayout` and `ImageItem.inGallery`), mobile `lib/inlineMedia.ts`, web `src/gallery.ts`.

## Mobile

**Mattermost and kChat copies.** `packages/provider-api/src/mediaAuth.ts` registers an account/token lease per origin. `ui/authorizedMedia.ts` uses native SHA-256 account and full-URL keys under a unique live-session directory, shared by `ui/authorizedImage.ts` and attachment exports. Only a current lease can download, publish or reuse bytes. Session cleanup removes its bearer and username map synchronously, deletes its directory and fences late downloads and renames. A stale cleanup cannot revoke a replacement account. First use removes the old unowned `authorized-media/` and `jointes/` caches and copies left by earlier processes. Files explicitly saved to Downloads or the gallery remain user-owned.

- **Images.** `AttachedImage` in `ui/messageRow.tsx`. A tap opens `ui/imageViewer.tsx`, a full-screen viewer in a native `Modal` with its own `GestureHandlerRootView` (a `Modal` is a separate native window the root gesture handler does not cover): pinch around the midpoint up to 5×, pan to the fitted picture’s edges, double tap a detail for 2.5× or again to reset, swipe down to close, and a save button (`saveInBackground` in `ui/attachmentActions.ts`). The protected URL is kept in context state and **never passed as an expo-router route parameter**, which would put a secret in a serialisable URL. Animated GIFs play through Fresco's animated-GIF support.
- **Video attachments.** The active card takes touches before the surrounding message row. Android uses a TextureView so the video and its frame stretch and clip together during overscroll. `ui/videoPlayer.tsx` requests a poster for small videos from the native video-compressor module. Android uses MediaMetadataRetriever and iOS uses AVAssetImageGenerator. Only pressing play mounts an expo-video player in the card, with native controls and fullscreen. The file card remains usable without the decoder.
- **Audio attachments and voice messages.** `ui/audioPlayer.tsx` (`expo-audio`) plays in place: play/pause, a tappable progress bar and a "rainbow comet" visualiser fed by `useAudioSampleListener`, a Hann-windowed FFT over log-spaced bands with high-band lift, automatic gain and per-bar smoothing. On Android the sample tap needs `RECORD_AUDIO` (already granted for recording); without it playback still works with idle bars. The player exists only once "play" is pressed (`ActiveAudioPlayer`): created per visible message, it buffered every voice note on screen (about 20 MB for twenty notes heard zero seconds). One player at a time, coordinated at module level. See [voice-messages.md](voice-messages.md).
- **Video-site cards.** `ui/embedCard.tsx` with `lib/videoLinks.ts` (`detectVideoLinks`, `videoId`, `isVideoLink`) and `videoMetas` in `lib/linkPreview.ts`. A card with the public thumbnail (rebuilt from the id for YouTube and Dailymotion, an aurora banner otherwise), a dark veil, a play button, and the title and channel when known. A tap calls `openExternalLink`, which hands the URL to the native app or the browser. Embedded playback would need a WebView, forbidden outside the call screen ([DEC-20261218-190b18](../decisions/DEC-20261218-190b18-mobile-webview-bounded.md), ROADMAP section 4.2). The pattern requires a host boundary, so `notyoutube.com/watch?v=...` does not match.
- **Text files and PDFs.** `ui/textFileCard.tsx` keeps the file row (share, save) and adds the text preview under it. A small PDF also gets a first-page button from `ui/pdfCard.tsx`. PdfRenderer on Android and PDFKit on iOS rasterize local files. The existing viewer loads neighboring pages on demand and supports pinch zoom. The native change requires a dev-client rebuild.
- **Galleries.** `messageRow.tsx` draws the grid; `ui/imageViewer.tsx` `openGallery(targets, index)` pages sideways across the message's pictures, each keeping pinch, double tap, swipe down and save. Mobile has no `#thumbnail` mark, so an unlinked image titled like a file of the same message (a Teams document's preview) stays apart.
- **Encrypted media.** `EncryptedAttachment` decrypts images, audio and video into the cache before showing them; above 25 MB (`ENCRYPTED_PREVIEW_MAX`) a medium is not decrypted for preview and stays a card to share or save.

## Desktop

- **Image viewer.** Single pictures and galleries fit to the available area, including small images. GPUI sizes the dialog from the window and fits the decoded image inside it. Zoom with the buttons, wheel, double-click or + and -. Drag to pan, press 0 or use Fit to reset. While the viewer has focus, Ctrl or Cmd with a zoom shortcut changes the image. Legacy GTK uses a scrollable picture with a wheel and zoom controls. All three desktop viewers limit zoom to 12× and reset it when changing pictures.

- GPUI video cards require a video track. The packaged gallery smoke also requires a picture uploaded to the screen for its MP4 fixture, even when AAC plays. Windows ships the H.264 parser and OpenH264 decoder alongside Media Foundation for AAC. The Windows smoke uses the installed plugin folder and a separate registry.

- **Account isolation.** GTK legacy attachment copies live in `rocket-vibe-rs/files-v2/<SHA-256 account tuple>`, with full URL digests and sanitized names. Old unscoped copies are removed on first use. Sign-out removes the account directory; closed sessions cannot return cached or late downloads. Decoded legacy textures also include the account identity in their key. SwiftUI `MediaStore` owns a unique temporary directory per view lifetime, clears it on `forget`/`close`, and rejects late results after close. A closed store also rejects current/cached reads, loads, local copies and new downloads independently of the background account's still-running session; new downloads fail with `session_closed` before creating a destination. Native providers keep their existing membership-fenced cache paths.

- **Images.** `rows::image_widget` (`rv-gtk/src/rows.rs`) loads the texture through `rv-gtk/src/media.rs`, which fetches each path once, shares the request among every widget waiting for it, and keeps decoded textures for the session (`TEXTURES`, cleared at session stop). Animated GIFs are decoded by `rv-core/src/animation.rs` into composited RGBA frames (a 0 or 10 ms delay plays at 100 ms, like browsers), within a 48 MB budget, the frames of the last 8 GIFs kept. A click opens `open_viewer`: an `adw::Dialog` that closes on a backdrop click (the dimmed backdrop otherwise acted as a window drag handle) with a right-click menu to copy, save as PNG, or open elsewhere. The image's alt text (8.5 stores the upload's caption in `image_alt`) is its tooltip.
- **Video attachments.** `rv-gtk/src/video.rs`: a 16:9 frame with the first image and a play badge, playing in the same frame with a controls bar, fullscreen on demand. The file is downloaded to a local copy first (protected files need the token, and the player reads a file), with progress on the card; a click during the download plays once it lands. The first image is not fetched for files over 25 MB (`POSTER_MAX_BYTES`).
- **Audio.** `cards::file` shows name, size and type with Play and Download; Play downloads then appends `gtk::MediaControls` (`audio_player`). Other files open in the default application.
- **PDF and text.** `rv-gtk/src/previews.rs` adds to the file card, once the small file is fetched, a PDF's first page (a click opens it in the default application) or a text's first lines with Show more. The page is drawn by the system's own tools, run as a separate process killed after 15 s: poppler's `pdftoppm` on Linux, Quick Look's `qlmanage` on macOS, and `pdf-page.ps1` using Windows.Data.Pdf on Windows. Without a renderer the card stays the file row. Rendered pages and texts are kept for the session (32 of each).
- **Galleries.** `rows::gallery_widget` places the tiles in a `gtk::Fixed`; `rows::open_gallery_viewer` is the viewer with previous / next in its header and the arrow keys, a new picture per image so a GIF's frames stop with it.
- **Media backend.** `rv-gtk/src/gst_stream.rs` (`for_file`) uses GTK's own media file when GTK has a backend, else a GStreamer `playbin` behind a `gtk::MediaStream` (Homebrew's GTK ships without one). Under NVIDIA's proprietary driver on Linux (`/proc/driver/nvidia/version` present), or with `RV_SOFTWARE_VIDEO=1`, video is drawn from CPU frames: the GL driver crashed in GTK's renderer on GPU frames, and WebKit drew its video black. `RV_MEDIA_BACKEND=gstreamer` forces the GStreamer path.
- **Video-site cards played in the card.** `cards::video_link`: provider, title, author; the title opens the browser, the thumbnail plays. `rv-core/src/player.rs` builds a page of ours holding the provider's embed in an iframe (`embed_url` with autoplay; ids restricted to `[A-Za-z0-9_-]`). YouTube refuses an embed loaded without a Referer (error 153), so the page is served from `ORIGIN` = `https://player.rocket-vibe.invalid`, a name that resolves nowhere, handed over by each engine. `navigation` keeps the main frame on that page; inside the embed the provider goes where it likes, but a user click leaving the player ("Watch on YouTube") opens the browser. Engines (`rv-gtk/src/player.rs`): WebKitGTK 6 in the card on Linux, with an ephemeral network session and hardware acceleration off when video is on CPU; on Windows (WebView2, `rv-native/src/windows_player.rs`) and macOS (WKWebView, `rv-native/src/macos_player.rs`) a GTK window cannot hold a native view, so the engine is laid over the card each frame and clipped to the scrolled list. A card's video keeps playing while scrolled away and back; leaving the room stops it (`cards::stop_players`, called when the message list clears).
- **SwiftUI.** `macos/Sources/RocketVibe/Player.swift`: `VideoCard` and `InlinePlayer`, a `WKWebView` loaded at rv-core's player origin, following `playerNavigation`, storing nothing. `FileCard` in `RoomView.swift` downloads a local copy with the account credentials. AVAssetImageGenerator produces a poster for small videos. On play, AVPlayerView appears in the card with a fullscreen toggle. Audio keeps the PlayerView overlay. For documents, a small PDF shows its first page (PDFKit's `thumbnail`) and opens in `PDFReader`, PDFKit's `PDFView` in an overlay, and a small text its first lines through rv-ffi `textPreview`; `ImageGallery` and `GalleryViewer` (`Media.swift`) are the grid and its viewer (arrows, Left / Right); `ImageViewer` (`Media.swift`) fits the original in a full-window overlay with pinch, drag, double-click and zoom buttons; pictures decode off the main thread at their drawn size and stay cached (`Pictures.swift`, `RocketVibeKit/MediaStore.swift`).

## Web

The server-delivered browser client supports ordinary media on its own origin. Encrypted-room content is explicitly excluded. `app.ts` fetches protected files with the authenticated API, checks their size and SHA-256, caches them per account/room and revokes local object URLs on signout or access withdrawal. Download progress uses the descriptor size rather than a response content length.

- **Video attachments.** `video-attachment.ts` ports the GTK 360-pixel 16:9 frame, first image and play badge. Posters download automatically up to 25 MB. A click during the download plays when it finishes. Inline controls show play/pause, elapsed time, position, remaining time, volume and fullscreen. The actual recorded/uploaded fixture plays in both Chromium and the mandatory Fedora GTK reference.
- **Images.** `image-attachment.ts` ports the standalone frame: natural width clamped to 120..360 pixels, proportional height capped at 300 and `cover` crop. The viewer fits the original to the viewport. Buttons, the wheel, double-click and keyboard control zoom up to 12×. Drag to pan and use Fit to reset. Its right-click menu prepares PNG for Copy/Save/Open; browser download maps opening in another application. Export is fenced to the current room membership and session. Room withdrawal closes the viewer and clears its image source. `tests/images.mjs` qualifies three image sizes, downloaded PNG dimensions and reaction/withdrawal behavior; it intercepts clipboard writes to verify the full-size payload without altering the user's OS clipboard.
- **Files by kind.** `attachmentKind` (`src/attachment-kind.ts`) decides video, audio, PDF, text or other for the timeline, quotes and the Media and files panel. A PDF's Open downloads through the checked path and opens a copy typed `application/pdf` in a new tab, the browser's own viewer; its object URL is revoked with the room's other file URLs (`src/object-urls.ts`, which keeps each URL's Blob because the CSP's `connect-src` cannot `fetch` a `blob:`). For a small PDF, `src/pdf-preview.ts` renders the first page from the same Blob using a lazy PDF.js module and same-origin worker. The queue runs one task at a time and cancels abandoned requests. A small text shows its first lines.
- **Galleries.** `src/gallery.ts` lays the grid out; the viewer of `image-attachment.ts` gains previous / next, the arrow keys and "i / n". A Vibez message carries one file, so a gallery shows only for imported or bridged messages with several images.
- **Audio and files.** `audio.ts` supplies inline controls below the GTK-style file header. `media-format.ts` follows the native human-readable size thresholds. Downloading a local copy maps GTK's default-application action; a browser cannot launch an arbitrary installed application directly.
- **Video sites.** `video-links.ts` recognizes canonical YouTube, Dailymotion and Vimeo identifiers, deduplicates them and caps cards at three. Native server-preview images supply thumbnails. `video.ts` ports the provider/title/author heading, thumbnail play badge and stop action. The provider iframe uses `strict-origin-when-cross-origin`, exposing only the serving origin and no room path or bearer header. The browser test intercepts provider responses and qualifies iframe identity and retention, not real vendor streaming.
- **Lifecycle.** `dom.ts::retainMessageMedia` keeps media widgets connected while updating the rest of a message. An iframe moved through a detached replacement row would lose its browsing context. Live reactions retain both the iframe's document and attachment fullscreen. Access withdrawal stops the private player and exits its fullscreen surface.

OS clipboard permission integration and external-provider streaming remain separate qualification debt. Browser codecs may differ from GTK's GStreamer backend.

## Parity

[parity](../parity.md) §3 marks images, video, audio and video-site cards done on both, and has a row each for files known by name, PDF and text previews, and galleries. Mobile and desktop playback and PDF previews are described in [DEC-20261220-f41083](../decisions/DEC-20261220-f41083-client-parity.md). The one designed difference is the video-site card: played inline on desktop, opened externally on mobile. Desktop's web engine therefore serves two uses, calls and these video cards (ROADMAP section 4.2).

## Sources

- [`packages/provider-api/src/mediaAuth.ts`](../../packages/provider-api/src/mediaAuth.ts)
- [`apps/mobile/lib/inlineMedia.ts`](../../apps/mobile/lib/inlineMedia.ts)
- [`apps/mobile/lib/inlineMedia.test.ts`](../../apps/mobile/lib/inlineMedia.test.ts)
- [`apps/mobile/ui/textFileCard.tsx`](../../apps/mobile/ui/textFileCard.tsx)
- [`apps/desktop/crates/rv-gtk/src/previews.rs`](../../apps/desktop/crates/rv-gtk/src/previews.rs)
- [`apps/desktop/crates/rv-ffi/src/model.rs`](../../apps/desktop/crates/rv-ffi/src/model.rs)
- [`apps/web/src/attachment-kind.ts`](../../apps/web/src/attachment-kind.ts)
- [`apps/web/src/text-preview.ts`](../../apps/web/src/text-preview.ts)
- [`apps/web/src/gallery.ts`](../../apps/web/src/gallery.ts)
- [`apps/web/src/object-urls.ts`](../../apps/web/src/object-urls.ts)
- [`apps/web/tests/attachment-kind.test.ts`](../../apps/web/tests/attachment-kind.test.ts)
- [`apps/web/tests/text-preview.test.ts`](../../apps/web/tests/text-preview.test.ts)
- [`apps/web/tests/gallery.test.ts`](../../apps/web/tests/gallery.test.ts)
- [`apps/mobile/lib/authorizedMediaCache.ts`](../../apps/mobile/lib/authorizedMediaCache.ts)
- [`apps/mobile/lib/authorizedMediaCache.test.ts`](../../apps/mobile/lib/authorizedMediaCache.test.ts)
- [`apps/mobile/ui/authorizedMedia.ts`](../../apps/mobile/ui/authorizedMedia.ts)

- [`apps/desktop/macos/Tests/RocketVibeKitTests/MediaFileCacheTests.swift`](../../apps/desktop/macos/Tests/RocketVibeKitTests/MediaFileCacheTests.swift)
- [`apps/desktop/crates/rv-core/src/session.rs`](../../apps/desktop/crates/rv-core/src/session.rs)
- [`apps/mobile/ui/messageRow.tsx`](../../apps/mobile/ui/messageRow.tsx)
- [`apps/mobile/ui/imageZoom.ts`](../../apps/mobile/ui/imageZoom.ts)
- [`apps/mobile/ui/imageZoom.test.ts`](../../apps/mobile/ui/imageZoom.test.ts)
- [`apps/desktop/crates/rv-gpui/src/viewer.rs`](../../apps/desktop/crates/rv-gpui/src/viewer.rs)
- [`apps/desktop/macos/Sources/RocketVibeKit/ImageZoom.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/ImageZoom.swift)
- [`apps/desktop/macos/Tests/RocketVibeKitTests/ImageZoomTests.swift`](../../apps/desktop/macos/Tests/RocketVibeKitTests/ImageZoomTests.swift)
- [`apps/mobile/ui/imageViewer.tsx`](../../apps/mobile/ui/imageViewer.tsx)
- [`apps/mobile/ui/videoPlayer.tsx`](../../apps/mobile/ui/videoPlayer.tsx)
- [`apps/mobile/ui/audioPlayer.tsx`](../../apps/mobile/ui/audioPlayer.tsx)
- [`apps/mobile/ui/embedCard.tsx`](../../apps/mobile/ui/embedCard.tsx)
- [`apps/mobile/ui/linkCard.tsx`](../../apps/mobile/ui/linkCard.tsx)
- [`apps/mobile/ui/attachmentActions.ts`](../../apps/mobile/ui/attachmentActions.ts)
- [`apps/mobile/ui/transferBar.tsx`](../../apps/mobile/ui/transferBar.tsx)
- [`apps/mobile/ui/externalLink.ts`](../../apps/mobile/ui/externalLink.ts)
- [`apps/mobile/lib/videoLinks.ts`](../../apps/mobile/lib/videoLinks.ts)
- [`apps/mobile/lib/linkPreview.ts`](../../apps/mobile/lib/linkPreview.ts)
- [`apps/mobile/lib/upload.ts`](../../apps/mobile/lib/upload.ts)
- [`apps/mobile/lib/attachment.ts`](../../apps/mobile/lib/attachment.ts)
- [`apps/desktop/crates/rv-core/src/media.rs`](../../apps/desktop/crates/rv-core/src/media.rs)
- [`apps/desktop/crates/rv-core/src/animation.rs`](../../apps/desktop/crates/rv-core/src/animation.rs)
- [`apps/desktop/crates/rv-core/src/player.rs`](../../apps/desktop/crates/rv-core/src/player.rs)
- [`apps/desktop/crates/rv-core/src/content.rs`](../../apps/desktop/crates/rv-core/src/content.rs)
- [`apps/desktop/crates/rv-gtk/src/rows.rs`](../../apps/desktop/crates/rv-gtk/src/rows.rs)
- [`apps/desktop/crates/rv-gtk/src/media.rs`](../../apps/desktop/crates/rv-gtk/src/media.rs)
- [`apps/desktop/crates/rv-gtk/src/video.rs`](../../apps/desktop/crates/rv-gtk/src/video.rs)
- [`apps/desktop/crates/rv-gtk/src/cards.rs`](../../apps/desktop/crates/rv-gtk/src/cards.rs)
- [`apps/desktop/crates/rv-gtk/src/gst_stream.rs`](../../apps/desktop/crates/rv-gtk/src/gst_stream.rs)
- [`apps/desktop/crates/rv-gtk/src/player.rs`](../../apps/desktop/crates/rv-gtk/src/player.rs)
- [`apps/desktop/crates/rv-native/src/windows_player.rs`](../../apps/desktop/crates/rv-native/src/windows_player.rs)
- [`apps/desktop/crates/rv-native/src/macos_player.rs`](../../apps/desktop/crates/rv-native/src/macos_player.rs)
- [`apps/desktop/macos/Sources/RocketVibe/Player.swift`](../../apps/desktop/macos/Sources/RocketVibe/Player.swift)
- [`apps/desktop/macos/Sources/RocketVibe/Media.swift`](../../apps/desktop/macos/Sources/RocketVibe/Media.swift)
- [`apps/desktop/macos/Sources/RocketVibe/RoomView.swift`](../../apps/desktop/macos/Sources/RocketVibe/RoomView.swift)
- [`apps/desktop/macos/Sources/RocketVibe/Composer.swift`](../../apps/desktop/macos/Sources/RocketVibe/Composer.swift)
- [`apps/desktop/macos/Sources/RocketVibe/Pictures.swift`](../../apps/desktop/macos/Sources/RocketVibe/Pictures.swift)
- [`apps/desktop/macos/Sources/RocketVibeKit/MediaStore.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/MediaStore.swift)
- [`apps/desktop/macos/Tests/RocketVibeKitTests/NativeEmojiTests.swift`](../../apps/desktop/macos/Tests/RocketVibeKitTests/NativeEmojiTests.swift)
- [`ROADMAP.md`](../../ROADMAP.md)
- [`apps/web/src/app.ts`](../../apps/web/src/app.ts)
- [`apps/web/src/api.ts`](../../apps/web/src/api.ts)
- [`apps/web/src/audio.ts`](../../apps/web/src/audio.ts)
- [`apps/web/src/video-attachment.ts`](../../apps/web/src/video-attachment.ts)
- [`apps/web/src/image-attachment.ts`](../../apps/web/src/image-attachment.ts)
- [`apps/web/src/video-links.ts`](../../apps/web/src/video-links.ts)
- [`apps/web/src/video.ts`](../../apps/web/src/video.ts)
- [`apps/web/src/media-format.ts`](../../apps/web/src/media-format.ts)
- [`apps/web/src/dom.ts`](../../apps/web/src/dom.ts)
- [`apps/web/tests/media.mjs`](../../apps/web/tests/media.mjs)
- [`apps/web/tests/images.mjs`](../../apps/web/tests/images.mjs)
- https://developers.google.com/youtube/iframe_api_reference
- https://developers.google.com/youtube/terms/required-minimum-functionality
