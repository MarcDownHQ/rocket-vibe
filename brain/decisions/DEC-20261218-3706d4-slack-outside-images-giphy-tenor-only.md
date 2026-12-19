# DEC-20261218-3706d4 Slack fetches outside images from Giphy and Tenor only

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (2026-11-07).

**When** 2026-11-07

**What** A Slack attachment's outside `image_url` is fetched only from `giphy.com` and `tenor.com` and their subdomains over https, default port, no userinfo and no credentials (`is_gif_host`, `isGifHost`, a regex on mobile); any other outside image stays out, and the attachment's `title_link` is the image itself.

**Why** Anyone who can post an attachment chooses `image_url`, and fetching it shows the viewer's address to that host as soon as the row renders; Giphy and Tenor are the same bargain as Teams' Giphy images. React Native's URL polyfill reads `https://evil.example/@giphy.com` as host giphy.com, hence the regex; Android draws `title_link` first.

**Where** `crates/rv-slack/src/translate.rs#is_gif_host` `packages/provider-slack/src/translator.ts#isGifHost` `apps/desktop/crates/rv-core/src/media.rs`

**Tests** `packages/provider-slack/src/translator.test.ts` `crates/rv-slack/src/translate.rs`

**Evidence** Moved from brain/decisions.md, section 'Slack fetches outside images from Giphy and Tenor only (2026-11-07)'. Commit 6f562731c.

**Revisit** If Slack starts proxying attachment images through its own file servers.
