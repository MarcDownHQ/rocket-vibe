# DEC-20261227-bd96ac Web room list activity

**Kind** Rule

**Status** active

**Who** The implementing agent chose the per-render computation to address sidebar latency.

**When** 2026-12-27

**What** Select the last visible message per room in one pass for each sidebar or switcher render. Compare durable positions as integers, then IDs as in the timeline. Keep roots before broadcast replies on a complete tie. Preserve the existing activity ranking in each view.

**Why** Rebuilding full timelines for each comparison and preview scanned 170,950,000 message entries for 500 rooms with 50 messages each. A broadcast reply older than the loaded root window cannot win. Recomputing from the model avoids stale previews after edits, removals and snapshot replacements.

**Where** `apps/web/src/store.ts#latestByRoom` `apps/web/src/store.ts#timelineOrder` `apps/web/src/ui/rooms.tsx#RoomList` `apps/web/src/panels.ts#roomSwitcher`

**Tests** `apps/web/tests/model.test.ts` `apps/web/scripts/bench-room-list.mjs` `apps/web/tests/composer.mjs`

**Evidence** At 00c48c835, a production React static render of 500 rooms took a median 1,462 ms over five samples after warm-up. The same fixture took 16 ms with zero timeline calls and identical markup after the change. See [the benchmark](../architecture/web-client.md#room-activity).

**Revisit** If a single pass becomes a bottleneck or the timeline changes how it admits or orders replies.
