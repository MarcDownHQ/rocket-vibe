# DEC-20261218-cc18ae Teams share links are resolved to a signed download URL at download time

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in 3412a8329.

**When** 2026-10-23

**What** Just before a download, a per-account resolver turns an attachment URL into a directly fetchable one: on Teams a SharePoint or OneDrive share becomes its short-lived, pre-signed Microsoft Graph download URL, resolved at that moment and never stored. The registry is keyed by the account's base URL and stands alone, as `lib/mediaAuth.ts` does, so a message row reaches it without importing the sync tree.

**Why** The Graph URL expires quickly, so a stored one would break later downloads, and the share link itself needs a signed-in browser.

**Where** `packages/provider-api/src/downloadResolver.ts#setDownloadResolver` `packages/provider-api/src/downloadResolver.ts#downloadResolverFor`

**Tests** `packages/provider-api/src/downloadResolver.test.ts`

**Evidence** Commit 3412a8329; the Teams provider registers it in `packages/provider-teams/src/index.ts`. No legacy decision entry.

**Revisit** If another provider needs a resolver with arguments beyond the URL, or Teams attachments carry direct URLs.
