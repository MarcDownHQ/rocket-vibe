# DEC-20261219-9a39e6 Teams messages we send carry Teams' own link preview

**Kind** Rule

**Status** active

**Who** The maintainer asked for it (a YouTube link sent from the app showed as a bare link in Teams web, 2026-12-19); the implementing agent chose the shape from probed messages and an upstream reference client.

**When** 2026-12-19

**What** After a Teams message is posted, its first public link (not SharePoint, OneDrive, Office, Teams or Skype links, never inside code) gets one `properties.links` entry, `{"@type": ".../HyperLink", "itemid": "0", url, previewenabled: true, preview: {previewurl, previewmeta, title, description}}`, written by `PUT …/messages/<id>/properties?name=links` with the list as a JSON string, only when two of image, title and description exist. The data comes from Teams' URL preview service (`<ams>/urlp/v1/url/info`); a YouTube link takes its title and channel from YouTube's oEmbed and its thumbnail through the service's image proxy, the service reading only YouTube's consent page. Best effort within 4 seconds: a failure leaves the message as sent. The YouTube app card Teams web attaches (`properties.cards`, an `InputExtension` span) is not sent: how a client sends it is unproven.

**Why** Teams clients draw the preview a message carries and never compute it for a received one, so a message without the property stays a bare link everywhere. Writing only fields Teams itself writes keeps the message readable by every Teams client.

**Where** `crates/rv-teams/src/lib.rs` `crates/rv-teams/src/previews.rs#link_entry` `crates/rv-teams/src/previews.rs#youtube_entry` `crates/rv-teams/src/previews.rs#first_link` `crates/rv-teams/src/service.rs#add_preview` `crates/rv-teams/src/service.rs#preview_entry` `crates/rv-teams/tests/fixtures/urlp-info.json` `packages/provider-teams/src/linkPreviews.ts#linkEntry` `packages/provider-teams/src/linkPreviews.ts#youtubeEntry` `packages/provider-teams/src/linkPreviews.ts#firstLink` `packages/provider-teams/src/outbox.ts` `packages/provider-teams/src/client.ts`

**Tests** `crates/rv-teams/src/previews.rs` (inline tests over `crates/rv-teams/tests/fixtures/urlp-info.json`) `packages/provider-teams/src/linkPreviews.test.ts` `packages/provider-teams/src/provider.test.ts`

**Evidence** Read-only probe of the account's own conversations on 2026-12-19 (`properties.links` and `properties.cards` of messages Teams web sent, the URL preview service's answer for two links), recorded in brain/architecture/teams.md; an upstream reference client's behaviour reported by the coordinator the same day (preview written after the post, first public link, two of three fields).

**Revisit** When a capture of Teams web sending a YouTube link shows how its app card is attached, or when Teams starts computing previews of received messages itself.
