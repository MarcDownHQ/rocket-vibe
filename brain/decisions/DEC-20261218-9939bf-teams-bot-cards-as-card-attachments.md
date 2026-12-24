# DEC-20261218-9939bf Teams bot cards become the apps' card attachments

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in bce680699 (desktop) and 688e5c8ac (mobile).

**When** 2026-12-10

**What** A Teams `RichText/Media_Card` message (Workflows, connectors, bots) carries its Bot Framework activity base64 in `<Swift b64>`; its Adaptive, hero, thumbnail and Office 365 connector cards, and lists, receipts, sign-ins and unknown cards by their words and links, are read into the same card attachments the apps already draw for Rocket.Chat and Vibez (a title, markdown text, fields, links, a colour, the shared `IntegrationCard` presentation).

**Why** One card model drawn by every app avoids a renderer per provider, and these messages carry no other readable body.

**Where** `crates/rv-teams/src/cards.rs` `packages/provider-teams/src/cards.ts#cardActivity` `packages/provider-api/src/cards.ts#IntegrationCard`

**Tests** `crates/rv-teams/src/cards.rs` `packages/provider-teams/src/cards.test.ts`

**Evidence** Commits bce680699, 688e5c8ac. No legacy decision entry.

**Revisit** If cards need actions the shared attachment cannot express (Adaptive Card inputs or submits).
