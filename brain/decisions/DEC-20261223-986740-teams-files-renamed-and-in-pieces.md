# DEC-20261223-986740 A file sent to Teams never replaces another, and a big one goes in pieces

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the Teams audit to be fixed (2026-12-23); an agent chose the rules below.

**When** 2026-12-23

**What** A file goes to its OneDrive or SharePoint folder with `conflictBehavior=rename`, under a name those stores accept, and the message carries the item Graph answered, by its id. Above 4 MiB the bytes go through an upload session in pieces of 5 MiB (a multiple of 320 KiB), resumed where Microsoft says it stopped; a session given up is deleted. A session looks for a free name first (`report 1.pdf`) and asks Graph to fail on a conflict, its own rename being reported as ignored. A transfer has no deadline on the whole, only on each piece (five minutes on the desktops). A chat's file is shared with its members; when Graph refuses the whole invitation each member is asked alone, and the file is sent once at least one of them has it. The chat with myself invites nobody.

**Why** The plain `PUT` by path replaced a file of the same name, so sending a second `image.png` changed what an older message showed. Microsoft takes at most 250 MB in one request and asks for a session above 4 MiB, and a total timeout cut slow uploads that were still moving. One guest or foreign account in a chat made the whole send fail.

**Where** `crates/rv-teams/src/upload.rs` `crates/rv-teams/src/service.rs` `packages/provider-teams/src/upload.ts` `packages/provider-teams/src/uploads.ts` `packages/provider-api/src/uploads.ts` `apps/mobile/ui/transportUpload.ts` `apps/mobile/ui/sync.tsx`

**Tests** `apps/desktop/crates/rv-core/tests/teams_reliability.rs` `packages/provider-teams/src/reliability.test.ts` `packages/provider-teams/src/uploads.test.ts`

**Evidence** Microsoft Graph documentation of `driveItem` uploads and `createUploadSession`. Replayed against fake servers; a live upload, small and in pieces, is still owed, on Android above all.

**Revisit** If a live upload shows Graph answering otherwise, or Microsoft changes the piece sizes.
