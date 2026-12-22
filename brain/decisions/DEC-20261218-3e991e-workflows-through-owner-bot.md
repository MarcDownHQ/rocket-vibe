# DEC-20261218-3e991e Workflows act through their owner's bot and are edited in forms

**Kind** Rule

**Status** active

**Who** The maintainer decided (RFC 0004).

**When** 2026-10-08

**What** Whoever may create a bot may build a workflow; what it does goes through the bot's own internal session; the editor is a settings page with native forms (a trigger and an ordered list of steps), not a graphical canvas, in every app; an administrator lists, disables and deletes workflows but never edits one.

**Why** Going through the bot makes scopes, memberships, budgets and the encrypted-room refusal apply without a second rule set, so a workflow can never do more than its bot; forms fit every platform natively; admins do not edit for the same reason they do not act as bots.

**Where** `apps/server/src/workflows.rs#managed`; `apps/server/src/workflows/engine.rs#ensure_session`; `apps/server/migrations/0053_workflows.sql`; `apps/desktop/crates/rv-gtk/src/workflow_forms.rs`; `apps/desktop/macos/Sources/RocketVibe/WorkflowsSection.swift`; `apps/mobile/ui/workflows.tsx`; `apps/web/src/workflow-forms.ts`. `apps/desktop/crates/rv-ffi/src/native_workflows.rs` `apps/desktop/crates/rv-gtk/src/settings/native_workflows.rs` `apps/desktop/crates/rv-core/src/native/workflows.rs`; `apps/web/src/workflows.ts#workflowsPage`; `apps/web/src/workflows-model.ts#WorkflowDraft`; `apps/mobile/app/answer-form.tsx`; `apps/mobile/ui/workflowsModel.ts`; `apps/desktop/macos/Sources/RocketVibeKit/WorkflowsModel.swift` `crates/rv-protocol/src/workflows.rs`

**Tests** `apps/server/tests/workflows.rs` (owners_edit_administrators_oversee_and_disabling_cancels_runs); `apps/mobile/ui/workflowsModel.test.ts`; `apps/web/tests/workflows-model.test.ts`; `apps/desktop/macos/Tests/RocketVibeKitTests/WorkflowsTests.swift`. `apps/desktop/crates/rv-gtk/src/tests/workflows.rs` `apps/desktop/crates/rv-core/tests/native_workflows.rs`; `apps/web/tests/workflows.mjs`; `apps/mobile/providers/vibez/workflowsTransport.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Product scope'. RFC 0004, recorded in a5d277c7b.

**Revisit** If workflows need branching or loops that a linear form cannot express.
