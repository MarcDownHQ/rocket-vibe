# DEC-20261218-5b68e7 Room triggers fire for people only and are re-checked at each event

**Kind** Rule

**Status** active

**Who** The maintainer decided the people-only rule; the branch review added the re-check at every event.

**When** 2026-10-08

**What** Joins, reactions and matching messages never start a run when a bot did them; watching reactions or messages needs the bot's `rooms:read`, checked again at every event, not only when saving.

**Why** A workflow's own posts can then never feed another workflow, so no loop detection is needed; a room that removed the bot stops feeding it.

**Where** `apps/server/src/workflows.rs#on_join`; `apps/server/src/workflows.rs#on_message`; `apps/server/src/workflows.rs#on_reaction`; `apps/server/src/workflows.rs#watching`; `apps/server/src/workflows.rs#reads`.

**Tests** `apps/server/tests/workflows.rs` (reactions_and_matching_messages_start_runs_for_people_only).

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Re-check added after review, 74ca289b6 (2026-10-09).

**Revisit** If bot-to-bot chaining becomes a wanted feature.
