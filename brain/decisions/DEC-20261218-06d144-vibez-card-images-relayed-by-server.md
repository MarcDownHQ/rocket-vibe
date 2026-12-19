# DEC-20261218-06d144 Card and sticker images are relayed by the server, never a proxy

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 02ca60b84).

**When** 2026-11-30

**What** Third-party pictures of image cards and sticker shelves are fetched by the server under the link-preview network rules and served only to the message's readers or the shelf's owner; a request names a message id or a shelf entry, never a URL, and only the relayed image types are accepted.

**Why** Clients must not contact third-party hosts, and an endpoint taking a URL would be an open proxy into whatever the server can reach.

**Where** `apps/server/src/card_images.rs#card_response` `apps/server/src/card_images.rs#sticker_response`

**Tests** `apps/server/src/card_images/tests.rs` `crates/rv-client/src/third_party_image_tests.rs` (routes_name_the_message_or_shelf_entry_never_a_url)

**Evidence** Commit 02ca60b84. brain/architecture/server.md, section What it serves (social).

**Revisit** If image cards must show animated or video media.
