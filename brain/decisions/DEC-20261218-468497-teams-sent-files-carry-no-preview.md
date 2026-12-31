# DEC-20261218-468497 Teams files the apps send carry no preview image

**Kind** Rule

**Status** superseded

**Who** An agent omitted previews after the 2026-10-24 probe. No maintainer decision was recorded.

**When** 2026-10-24

**What** Outgoing Teams files were sent as file cards without an attached thumbnail.

**Why** The first object creation request failed with a platform identification error. The agent attributed this to the User-Agent. A successful request in the same probe supplied client version, migration, origin and referrer headers without changing the User-Agent.

**Where** `crates/rv-teams/src/service.rs#send_file` `crates/rv-teams/src/service.rs#upload_file` `packages/provider-teams/src/uploads.ts`

**Tests** `packages/provider-teams/src/uploads.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Teams files the apps send carry no preview image (2026-10-24)'. Live asyncgw probe dated 2026-10-24.

**Revisit** Superseded by DEC-20261231-12572c.
