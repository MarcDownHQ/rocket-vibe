# DEC-20270101-8f67e0 GPUI chat selection

**Kind** Rule

**Status** active

**Who** The maintainer requested a single selection between history and composer. The agent chose to collapse the draft selection only when message text is selected.

**When** 2027-01-01

**What** Focus in the draft or subject clears the message selection. Selecting message text collapses the input range at the caret. Copy reads only the visible history before falling through to the editor.

**Why** The window intercepts Copy before input shortcuts. A stale selection in history can take precedence over a newly selected draft. A plain click in history must still preserve the saved paste position.

**Where** `apps/desktop/crates/rv-gpui/src/message_list.rs#clear_selection`, `apps/desktop/crates/rv-gpui/src/composer.rs#new`, `apps/desktop/crates/rv-gpui/src/chat.rs#selection_text`, `apps/desktop/crates/rv-gpui/src/thread.rs#new`, `apps/desktop/crates/rv-gpui/src/call_chat.rs#new`, `apps/desktop/crates/rv-gpui/src/smoke/gallery.rs#start`

**Tests** `apps/desktop/tests/ui/check_clipboard.py`

**Evidence** GPUI retains an input range on blur, and the message list tracks its own range independently. The clipboard check alternates between both surfaces before a paste.

**Revisit** If room and thread editors appear side by side or the toolkit coordinates selections.
