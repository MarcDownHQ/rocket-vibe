# DEC-20261223-c0a710 A Teams message the apps cannot draw says what it is

**Kind** Rule

**Status** active

**Who** The maintainer asked that no message vanish or show empty (2026-12-23); an agent chose the kinds, their wording and what stays hidden.

**When** 2026-12-23

**What** Each chat service kind is read into the shapes the apps already draw: audio, video, pictures and files of Teams' object store, cards, quotes with their own files for forwarded messages, and system events for recordings, contacts and locations. A message kind with no such shape is the event `rv-unsupported` (with the kind's name), `rv-unsupported-card`, `rv-unsupported-poll` or `rv-unsupported-call`, worded per app language. Only what Teams itself draws nowhere stays hidden: `Control/*`, thread events the apps do not know, meeting objects, call logs, and transcript rows outside a one-to-one chat. A card without a word shows its buttons or `Card`. Objects named by Skype's host are asked of the account's own gateway, the only host its token goes to. Both providers read one corpus of HTML and one of messages.

**Why** A dropped or empty row looks like a lost message and leaves the reader no reason to open Teams. One corpus keeps the Rust and TypeScript readers from drifting.

**Where** `crates/rv-teams/src/kinds.rs#read` `crates/rv-teams/src/media.rs#attachments` `crates/rv-teams/src/cards.rs#listed` `crates/rv-teams/src/html.rs` `crates/rv-teams/src/lib.rs` `packages/provider-teams/src/kinds.ts#readKind` `packages/provider-teams/src/media.ts#mediaAttachments` `packages/provider-teams/src/cards.ts#listedCards` `packages/provider-teams/src/html.ts` `apps/desktop/crates/rv-core/src/i18n.rs#system_message` `apps/desktop/crates/rv-core/src/notify.rs#carried` `apps/desktop/crates/rv-core/src/session.rs` `apps/mobile/lib/systemMessages.ts#systemText` `apps/mobile/ui/messages.ts`

**Tests** `crates/rv-teams/tests/messages.json` `crates/rv-teams/tests/messages.rs` `packages/provider-teams/src/messages.test.ts` `packages/provider-teams/src/cards.test.ts` `apps/mobile/lib/systemMessages.test.ts`

**Evidence** Shapes read from open Teams clients' behaviour and Microsoft's Bot Framework card reference, not from live messages; [Teams architecture](../architecture/teams.md#message-kinds) lists what a live check still owes.

**Revisit** When a live message contradicts the corpus, or an app gains a native poll or location for Teams.
