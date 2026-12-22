# DEC-20261218-480f71 Provider marks on the server rail

**Kind** Rule

**Status** active

**Who** The maintainer decided (2026-11-02), correcting the first take of 2026-10-31.

**When** 2026-11-02

**What** A rail tile without its server's own icon shows the provider's mark (Rocket.Chat, Mattermost, kChat, Slack, Microsoft Teams, WhatsApp), never the host's initial nor RocketVibe's icon, which only a Vibez server without an icon keeps; marks are rendered from Simple Icons (CC0) and, for Slack and Teams, public-domain Wikimedia Commons files; workspace icons that need an authenticated call per account are not read.

**Why** The maintainer meant the service's own identity, not RocketVibe's; the marks identify which service an account belongs to (nominative use).

**Where** `apps/desktop/crates/rv-core/src/server_icon.rs#fallback` `apps/mobile/lib/providerMark.ts` `scripts/generate-brand-tiles.mjs` `scripts/brand-tiles/*.svg` `apps/mobile/assets/brands/*.png` `apps/desktop/crates/rv-core/assets/brands/*.png` `apps/mobile/lib/serverIcon.ts#serverIconUri`

**Tests** `apps/mobile/lib/providerMark.test.ts` `apps/desktop/crates/rv-core/src/server_icon.rs` `apps/mobile/lib/serverIcon.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Calls go native on every provider, research first (2026-11-02)', bullet 'Provider marks on the server rail'. Commit a259e0f63. Sources and brand guidelines in `scripts/brand-tiles/NOTICE.md`.

**Revisit** If reading Slack `team.info`, a Mattermost team image or a Teams tenant logo becomes cheap enough to do per account.
