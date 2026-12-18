# DEC-20261218-8c477b Shared content goes to an existing conversation

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 1a4957bd9.

**When** 2026-07-12

**What** The share target previews the shared files or text, prefills the caption with the shared text or URL, and sends only to a conversation already in the local list (channels, groups, DMs); no destination is invented.

**Why** Creating a room or DM from a share is an unrelated decision; picking from local rows works offline and avoids a server search.

**Where** `apps/mobile/app/share.tsx`

**Tests** `apps/mobile/lib/uploadQueue.test.ts`

**Evidence** Commit 1a4957bd9 (2026-07-12, share target); brain/features/sharing-and-links.md.

**Revisit** If users ask to start a conversation from a share.
