# DEC-20261218-117031 kChat sends carry no delivery marker

**Kind** Rule

**Status** active

**Who** Unknown who chose. Implemented in 63ac7fc18.

**When** 2026-10-14

**What** On kChat accounts the text outboxes leave out `props.rocket_vibe_client_id`; a send whose answer was lost and cannot be confirmed stays a visible uncertain failure (delivery could not be confirmed) instead of being replayed. Mattermost accounts keep the marker.

**Why** kChat answers 422 to a post whose props hold any key it does not know. Without the marker a lost answer can only be checked by text, which cannot tell this send from an earlier identical one; a duplicate post is worse than a failure the user can discard, and pending_post_id deduplication is only a short-lived cache.

**Where** `apps/mobile/providers/mattermost/outbox.ts#marked`, `apps/desktop/crates/rv-core/src/outbox.rs#pass_mattermost`, `apps/desktop/crates/rv-core/src/outbox.rs#mine_on_server`

**Tests** `apps/mobile/providers/mattermost/outbox.test.ts`, `apps/desktop/crates/rv-core/tests/outbox.rs` (a_kchat_send_carries_no_props, a_kchat_send_whose_answer_was_lost_is_never_replayed)

**Evidence** Moved from brain/decisions.md, section 'kChat sends carry no delivery marker (2026-10-14)'. kChat's props refusal probed 2026-10-14 (brain/architecture/mattermost-facts.md). Commit 63ac7fc18.

**Revisit** When kChat accepts custom props keys or stores pending_post_id durably.
