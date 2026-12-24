# DEC-20261223-965b3b Editing a Teams message keeps what the apps do not draw

**Kind** Rule

**Status** active

**Who** The maintainer asked that an edit never delete undrawn content (2026-12-23); an agent chose to keep whole blocks.

**When** 2026-12-23

**What** An edit replaces only the blocks of HTML whose lines changed. The blocks before and after keep their own HTML, and what the changed ones hold without showing it (clips, stickers, forwards, cards, unknown elements) stays beside the new words, with the mentions, files, cards, `qtdMsgs` and `originalMessageContext` properties it needs. A kind that is not text is refused. A reply whose original cannot be read waits instead of leaving without its quote. Typed formatting leaves as Teams' HTML: nested and numbered lists, emphasis around links and code.

**Why** Rebuilding the message from the text the apps show deleted, for everyone, whatever that text does not carry.

**Where** `crates/rv-teams/src/compose.rs#compose_edit` `crates/rv-teams/src/compose.rs#undrawn` `crates/rv-teams/src/html.rs#blocks` `crates/rv-teams/src/marks.rs` `packages/provider-teams/src/compose.ts#composeEdit` `packages/provider-teams/src/compose.ts#undrawn` `packages/provider-teams/src/html.ts` `packages/provider-teams/src/marks.ts` `packages/provider-teams/src/outbox.ts`

**Tests** `crates/rv-teams/src/compose.rs` `packages/provider-teams/src/compose.test.ts` `packages/provider-teams/src/provider.test.ts`

**Evidence** Fixtures only: no edited message with a clip or a card was looked at in Teams.

**Revisit** If Teams refuses kept markup in an edit, or offers an edit of the words alone.
