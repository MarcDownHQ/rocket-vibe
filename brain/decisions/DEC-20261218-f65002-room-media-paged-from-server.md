# DEC-20261218-f65002 A room's media and files are paged from the server

**Kind** Rule

**Status** active

**Who** The maintainer requested a WhatsApp-like gallery (2026-12-05); the implementing agent chose the shape, each provider's source and the page sizes.

**When** 2026-12-05

**What** A room's "Media and files" shows two tabs (images and videos as a grid, other files as a list) read newest first from each provider's own file listing a page at a time as the tab scrolls, in one `RoomFile` page shape (Rocket.Chat `{channels|groups|im}.files` by room type and offset, Mattermost `teams/<team>/files/search` with `in:<channel>` paged until a page comes back empty, Vibez the room files route), leaves out incomplete uploads, caches nothing beyond the attachment layer, and opens each item through the timeline's own viewer and file cards with the attachment's source path; a Vibez private room shows the files its open view already decrypted instead of asking the server.

**Why** The device keeps only the recent window of each room, so only the server knows every upload, and neither server lists a room's files with their message (Mattermost also ignores `per_page` on that search); one page shape lets one screen serve every provider, and reusing the attachment path keeps authentication, caching and decryption in one place.

**Where** `apps/desktop/crates/rv-gtk/src/gallery.rs` `apps/desktop/crates/rv-core/src/room_files.rs#rocketchat_page` `apps/desktop/crates/rv-core/src/room_files.rs#mattermost_page` `apps/mobile/app/room-media.tsx` `apps/mobile/lib/roomFiles.ts#localRoomFiles` `apps/mobile/providers/rocketchat/files.ts#FILE_PAGE` `apps/mobile/providers/mattermost/files.ts#MmRoomFiles` `apps/mobile/providers/vibez/roomFiles.ts#vibezFilePage` `apps/web/src/media-gallery.ts#mediaGallery` `apps/web/src/room-files.ts#roomFiles` `apps/desktop/macos/Sources/RocketVibe/RoomFiles.swift` `apps/desktop/macos/Sources/RocketVibeKit/RoomFiles.swift`

**Tests** `apps/desktop/crates/rv-core/src/room_files.rs` (inline unit tests, run by `.github/workflows/desktop.yml`) `apps/mobile/lib/roomFiles.test.ts` `apps/mobile/providers/rocketchat/files.test.ts` `apps/mobile/providers/mattermost/files.test.ts` `apps/mobile/providers/vibez/roomFiles.test.ts` `apps/web/tests/room-files.test.ts` `apps/web/tests/media-gallery.mjs`

**Evidence** brain/features/media-gallery.md ("user request, 2026-12-05"). Commits c974208aa (rv-core and rv-ffi), 81f2580b9 (GTK dialog), d65b80c3b (mobile providers), 2026-12-05. The Rocket.Chat and Mattermost listing routes were probed on 2026-12-05 (AGENTS facts "A room's files", "A channel's files"). The GTK dialog has no tests of its own.

**Revisit** If the local store starts keeping a room's full history, a gallery must work offline, Mattermost adds a per-channel file route, or a provider returns a file's message id (then link each file to its message).
