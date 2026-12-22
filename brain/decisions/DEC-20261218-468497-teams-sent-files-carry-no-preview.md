# DEC-20261218-468497 Teams files the apps send carry no preview image

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent after the 2026-10-24 probe.

**When** 2026-10-24

**What** Files the apps send to Teams go without the asyncgw preview image and show as file cards without a thumbnail; the apps never present Microsoft's web client user agent to get one.

**Why** Teams' asyncgw object store creates an object only for a User-Agent it recognises as Microsoft's own client (an honest `RocketVibe/<version>` gets 400, probed 2026-10-24); impersonating Microsoft's client misrepresents the app and puts the account at risk. Reading others' images only needs the skype token and still works.

**Where** `crates/rv-teams/src/service.rs#send_file` `crates/rv-teams/src/service.rs#upload_file` `packages/provider-teams/src/uploads.ts`

**Tests** `packages/provider-teams/src/uploads.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Teams files the apps send carry no preview image (2026-10-24)'. Live asyncgw probe dated 2026-10-24.

**Revisit** If asyncgw accepts third-party user agents or Microsoft documents a preview upload API.
