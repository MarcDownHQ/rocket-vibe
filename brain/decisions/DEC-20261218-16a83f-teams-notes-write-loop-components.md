# DEC-20261218-16a83f Teams notes write Loop's own components by replaying Loop

**Kind** Rule

**Status** active

**Who** The maintainer decided Teams notes write real Loop components (2026-11-07). The implementing agent chose to replay captured Loop batches for new tables and task lists.

**When** 2026-11-07

**What** Teams notes write real lists, quotes, checkboxes and tables, each write copying an operation seen in the page's op history or Loop's bundle and confirmed in Teams' web app; a new table or task list replays the batch Loop itself sent (captured in `crates/rv-teams/templates`, authorship stripped, ids renewed on use, sized by the existing row and column code).

**Why** Markdown as text is not what Teams users see; a table or task list is 20 to 30 linked data stores whose shapes nothing documents (a task list carries Planner's connector and schedulers), so a hand-written one could read fine here, break in Teams and cost the page.

**Where** `crates/rv-teams/src/notes.rs#NEW_TABLE` `crates/rv-teams/src/notes.rs#from_template` `crates/rv-teams/src/notes/live.rs` `crates/rv-teams/templates/loop-table.json` `crates/rv-teams/templates/loop-tasklist.json` `packages/provider-teams/src/loopTemplates.ts` `packages/provider-teams/src/notes.ts`

**Tests** `packages/provider-teams/src/notes.test.ts` `crates/rv-teams/data/notes-snapshot.json` `crates/rv-teams/data/notes-formatted.json` `crates/rv-teams/src/notes.rs`

**Evidence** Moved from brain/decisions.md, section 'Teams notes write Loop's own components (2026-11-07)' and 'New Loop components replay Loop's own batch (2026-11-07)', merged: the first entry's 'creating a table or task list is not done' was overtaken the same day by commit 5fc90384a.

**Revisit** When a Teams update changes what its client writes for a new table or task list; recapture the templates.
