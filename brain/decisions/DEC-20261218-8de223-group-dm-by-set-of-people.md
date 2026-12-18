# DEC-20261218-8de223 A group DM is the one room of its set of people

**Kind** Rule

**Status** active

**Who** unknown, implemented on the group DMs branch (e55c79f26).

**When** 2026-10-22

**What** Opening a group DM asks the server for the room of that set of people: Rocket.Chat `im.create` with the usernames as one comma-separated string, Mattermost `POST /channels/group` with my id first after resolving missing ids, both giving the same room back for the same set; a refused creation rejects instead of opening nowhere.

**Why** Both servers are idempotent on the set, so asking again reopens the existing conversation instead of duplicating it; failing loudly avoids an empty screen for a refused size or an unknown person.

**Where** `apps/mobile/providers/mattermost/actions.ts#openOrCreateGroupDm` `apps/mobile/providers/rocketchat/actions.ts`

**Tests** `apps/mobile/providers/mattermost/groupDm.test.ts`

**Evidence** Commit e55c79f26 (2026-10-22); server behaviour probed on Rocket.Chat 8.5.1 and Mattermost 11.11 on 2026-10-22 (standing instructions, 'Group DMs' and `POST /channels/group`).

**Revisit** If a server stops being idempotent on the member set.
