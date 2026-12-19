# DEC-20261219-e66b64 A message Teams blocked shows as a notice, and a default-blocked file type is refused before upload

**Kind** Rule

**Status** active

**Who** The maintainer asked for Teams' blocked-file messages to read as Teams shows them, never as an empty "(edited)" message, and for the upload to be refused up front when the blocked types are knowable; an agent chose the event form and Microsoft's default list (Claude, branch `fix/teams-messages`).

**When** 2026-12-19

**What** A Teams message carrying `properties.policyViolation` is the event `rv-blocked-file` when `violationType` is `wft` (its parameter the blocked file names, from `properties.files` or the last segment of each `properties.atp` `URL`), else `rv-blocked`; neither carries an edit mark. A file whose extension is on Microsoft's default weaponizable-file list (53 extensions) is refused before upload on Teams with the existing "refuses .ext files" error; a tenant's own list or a disabled protection is not read, so such a tenant cannot send those types from these apps.

**Why** Teams empties a blocked message's content and drops its files, so it showed as an empty edited message; Teams itself shows a blocked notice and the file. The tenant setting is admin-side (`Set-CsTeamsMessagingConfiguration -FileTypeCheck`), with no read on the chat service found, and the default list is public and on by default.

**Where** `crates/rv-teams/src/translate.rs#blocked` `crates/rv-teams/src/translate.rs#blocked_extension` `packages/provider-teams/src/translate.ts#blockedExtension` `packages/provider-teams/src/uploads.ts` `packages/provider-api/src/provider.ts` `apps/mobile/ui/composer.tsx` `apps/desktop/crates/rv-core/src/session.rs#attach_in` `apps/desktop/crates/rv-core/src/i18n.rs#system_message`

**Tests** `crates/rv-teams/src/translate.rs#a_message_teams_blocked_for_its_file_type_names_the_file`, `crates/rv-teams/src/translate.rs#the_file_types_teams_blocks_by_default_are_known_before_sending`; `apps/desktop/crates/rv-core/src/i18n.rs#system_messages`; `packages/provider-teams/src/translate.test.ts`

**Evidence** Read-only probe of four blocked messages on a work tenant, 2026-12-19: empty `content`, `edittime`, no `files`, `atp` with the file's address, `policyViolation {dlpAction: 2, state: 1, violationType: "wft", justificationText: "LinkScannerViolationHandler"}`; the default list from learn.microsoft.com "Weaponizable file protection in Microsoft Teams" (updated 2026-12-03); brain/architecture/teams.md, Blocked messages.

**Revisit** When the chat service exposes the tenant's block list, when a blocked message is seen with other `violationType` values worth their own wording, or when Microsoft changes its default list.
