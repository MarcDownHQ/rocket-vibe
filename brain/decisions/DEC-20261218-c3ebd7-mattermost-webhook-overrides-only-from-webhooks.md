# DEC-20261218-c3ebd7 Mattermost webhook overrides apply only to webhook posts

**Kind** Rule

**Status** active

**Who** Unknown who chose; prompted by comparing kChat's own client. Implemented in b594362dc (desktop) and 72962a645 (mobile).

**When** 2026-10-17

**What** A Mattermost or kChat post shows `override_username` and `override_icon_url` only when `from_webhook` is set, as Mattermost's webapp does; otherwise the real author shows. The override icon is fetched without the account's token.

**Why** Without the from_webhook check a user's post could pass for an integration by setting props; a token never leaves for another origin (the media rule).

**Where** `apps/mobile/providers/mattermost/translator.ts#webhookAlias`, `apps/desktop/crates/rv-core/src/mattermost/translate.rs#message`

**Tests** `apps/mobile/providers/mattermost/translator.test.ts`, `apps/desktop/crates/rv-core/src/mattermost/translate.rs` (unit tests)

**Evidence** Moved from brain/decisions.md, section 'Mattermost posts read as the official apps show them (2026-10-17)'. Commits b594362dc and 72962a645.

**Revisit** When Mattermost changes which posts may carry overrides.
