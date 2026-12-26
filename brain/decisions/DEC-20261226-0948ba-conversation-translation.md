# DEC-20261226-0948ba Conversation translation

**Kind** Rule

**Status** active

**Who** The maintainer requested conversation controls, a simpler translation menu and a clearer draft review. The agent chose a session-only visibility switch that pauses future automatic requests and keeps cached results.

**When** 2026-12-26

**What** On GTK, put visibility and automatic translation in conversation details, including direct chats and WhatsApp groups. Confirm a source language and provider access before enabling a rule. Stop it immediately. Limit the result menu to copy, changing the target once and hiding that result. Indicate pending work and distinguish the draft replacement from both comparison texts. Keep explicit confirmation before replacing the draft and a separate send action.

**Why** A per-message menu should act on one result. Hiding translations should let someone read the originals without paying for more translations as they scroll. Retain the saved rule for when results are shown again, and keep custom actions independent.

**Where** `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-gtk/src/chat.rs`, `apps/desktop/crates/rv-gtk/src/details.rs`, `apps/desktop/crates/rv-gtk/src/translation.rs`, `apps/desktop/crates/rv-gtk/src/translation/conversation.rs`, `apps/desktop/crates/rv-gtk/src/translation/draft.rs`, `apps/desktop/crates/rv-gtk/src/settings.rs`.

**Tests** `apps/desktop/crates/rv-gtk/src/translation/conversation.rs`, `apps/desktop/crates/rv-gtk/src/translation/draft.rs`, `apps/desktop/crates/rv-gtk/src/settings.rs`.

**Evidence** [Personal message actions](../features/personal-actions.md) describes the scope of the conversation rule and provider access.

**Revisit** When conversation visibility is stored across sessions or other clients adopt the same controls.
