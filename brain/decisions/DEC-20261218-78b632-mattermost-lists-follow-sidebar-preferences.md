# DEC-20261218-78b632 Mattermost and kChat lists follow the account's sidebar preferences

**Kind** Rule

**Status** active

**Who** unknown who chose; implemented in 2fa8af315, 3bb61c62c and b910dce9e on the Mattermost provider branch.

**When** 2026-10-09

**What** On Mattermost and kChat the room list uses the account's sidebar categories and favourites, leaves out direct and group conversations closed by `direct_channel_show` / `group_channel_show`, keeps the most recent within `sidebar_settings/limit_visible_dms_gms` (40 by default) while always listing one with something unread, and reads and writes those list settings as the same preferences.

**Why** Listing every DM channel ever opened showed conversations the user had closed in the official clients; preferences make a change in one client show in the others, as kChat's web app does.

**Where** `apps/mobile/providers/mattermost/categories.ts#MmCategories` `apps/mobile/providers/mattermost/sidebar.ts#DEFAULT_DM_LIMIT` `apps/mobile/providers/mattermost/sidebarSettings.ts#mattermostSidebarSettings`

**Tests** `apps/mobile/providers/mattermost/categories.test.ts` `apps/mobile/providers/mattermost/sidebar.test.ts`

**Evidence** Commits 2fa8af315 (2026-10-08, categories and favourites), 3bb61c62c (2026-10-09, closed conversations and the DM limit) and b910dce9e (2026-10-09, list settings); kChat preference names in the standing instructions.

**Revisit** If Mattermost replaces sidebar categories or the preference names.
