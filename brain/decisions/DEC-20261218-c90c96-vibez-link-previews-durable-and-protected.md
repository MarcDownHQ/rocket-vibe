# DEC-20261218-c90c96 Vibez link previews are durable bounded jobs served as protected images

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 74c14a792).

**When** 2026-10-03

**What** The server unfurls links in durable leased jobs whose network and image work runs outside every SQL transaction; publishing a preview re-checks the lease, the content's lifetime and the data epoch. A preview carries text metadata and an immutable, member-protected image (at most 3 previews, URLs of at most 2048 bytes); HTML, executable embeds and remote image URLs never reach clients.

**Why** A slow or hostile site must not hold database locks or block sends, a preview must vanish with the message it belongs to, and a client must never load a third-party URL that would reveal its address or run foreign markup.

**Where** `apps/server/src/link_previews.rs#enqueue` `apps/server/src/link_previews.rs#drain` `apps/server/src/link_previews.rs#image_response` `crates/rv-protocol/src/link_previews.rs#validate` `crates/rv-protocol/src/link_previews.rs#MAX_PREVIEWS`

**Tests** `apps/server/src/link_previews/tests.rs` `crates/rv-protocol/tests/link_previews.rs`

**Evidence** Commit 74c14a792 ("add durable bounded link previews and private images"). docs/protocol/LINK_PREVIEWS.md. The network guard itself is the separate shared-collector record.

**Revisit** If rich embeds (video players) are wanted.
