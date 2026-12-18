# DEC-20261218-1a2422 Message actions mirror the server rules

**Kind** Rule

**Status** active

**Who** Unknown who asked; actions sheet in 9f75ec29c, permission sources in 12620a08a.

**When** 2026-09-29

**What** Which actions a message offers is one pure function using the server's own rules: permissions granted when one of my global or room roles carries them (`permissions.listAll`, read once per session and account and kept in memory, a failure not cached) and the edit window from the `Message_AllowEditing_BlockEditInMinutes` setting, not a permission; until the rules load, only what a member can do on their own messages plus pinning is shown.

**Why** The server stays the authority, so a wrongly shown action fails cleanly, while `permissions.listAll` weighs about 270 KB and changes rarely.

**Where** `apps/mobile/lib/messageActions.ts#possibleActions` `apps/mobile/lib/messageActions.ts#rulesFromSettings` `apps/mobile/lib/permissions.ts#grantedPermissions`

**Tests** `apps/mobile/lib/messageActions.test.ts` `apps/mobile/lib/permissions.test.ts`

**Evidence** Actions since 9f75ec29c (2026-07-10), permissions 12620a08a (2026-09-29), probed on 8.5. `lib/actionsMessage.ts` renamed in 0dd3a645d.

**Revisit** Revisit when Rocket.Chat changes its edit, delete or pin checks, or exposes effective permissions per room.
