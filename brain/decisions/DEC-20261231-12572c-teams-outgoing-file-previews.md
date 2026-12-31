# DEC-20261231-12572c Teams outgoing file previews

**Kind** Rule

**Status** active

**Supersedes** DEC-20261218-468497

**Who** The maintainer requested previews for outgoing Teams files. The agent chose Graph thumbnails and a four-second deadline.

**When** 2026-12-31

**What** Attach a thumbnail to a Teams file in a channel or chat when Graph provides one and the Teams object store accepts it. Give the destination conversation read access. Send the original file card and caption even when the preview fails.

**Why** Recipients can see the file before opening it. Graph can generate thumbnails for documents as well as images. Using the stored item's thumbnail avoids copying the full file into a second store.

**Where** `crates/rv-teams/src/service.rs#file_preview` `crates/rv-teams/src/service.rs#send_file` `packages/provider-teams/src/client.ts#uploadPreview` `packages/provider-teams/src/uploads.ts#sendMessage`

**Tests** `apps/desktop/crates/rv-core/tests/teams_reliability.rs` `packages/provider-teams/src/uploads.test.ts`

**Evidence** The 2026-10-24 probe created an attached object and uploaded its bytes (both 201). The view returned 200 with authentication and 401 without it. The message retained its preview. The [Graph thumbnail API](https://learn.microsoft.com/en-us/graph/api/driveitem-list-thumbnails?view=graph-rest-1.0) supplies the signed image URL and dimensions.

**Revisit** If Teams changes the attachment protocol or Graph thumbnail generation regularly misses the deadline.
