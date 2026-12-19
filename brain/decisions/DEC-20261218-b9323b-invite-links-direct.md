# DEC-20261218-b9323b Invite links are shared in their direct form

**Kind** Rule

**Status** active

**Who** unknown, implemented in 98f56c454.

**When** 2026-10-10

**What** The apps share <Site_Url>/invite/<id> rather than the go.rocket.chat URL findOrCreateInvite returns by default.

**Why** The workspace's address must not transit through a third party, the same reason push content stays hidden; the server's own web client opens the direct link.

**Where** `apps/mobile/lib/invites.ts#directInviteLink`; `apps/desktop/crates/rv-core/src/actions.rs#invite_link`; `apps/mobile/ui/roomInvite.tsx`.

**Tests** `apps/mobile/lib/invites.test.ts`; `apps/desktop/crates/rv-core/src/actions.rs` unit test (invite_links_are_direct).

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Probed on 8.5.1 on 2026-10-10 (brain/architecture/rocket-chat-facts.md).

**Revisit** If the direct link stops being served by Rocket.Chat.
