# DEC-20261218-b2ed61 Omnichannel, UiKit blocks, OTR and OTA updates are out of scope

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-07-09

**What** Omnichannel/livechat, interactive UiKit blocks (unknown `blocks` are ignored while `attachments` and `md` render), OTR (removed in Rocket.Chat 8.0) and over-the-air updates are deliberately not built; server administration left this list on 2026-10-07.

**Why** A personal client for one workspace does not need them, and writing the exclusions down prevents scope drift.

**Where** `apps/mobile/providers/rocketchat/translator.ts` keeps attachments and md and drops other content; `apps/desktop/crates/rv-core/src/parse.rs` does the same on desktop.

**Tests** `apps/mobile/lib/normalize.test.ts` covers what a Rocket.Chat message keeps.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Roadmap 687585f4c (2026-07-09). No test asserts the absence of a feature.

**Revisit** When a used server starts relying on UiKit apps or omnichannel rooms.
