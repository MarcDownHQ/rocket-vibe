# DEC-20261218-77c754 An old message opens in a context window, never stored

**Kind** Rule

**Status** active

**Who** unknown, recorded in 37442da15.

**When** 2026-10-05

**What** Opening an old message reads a window around it straight from the server and joins the local store only once the window reaches the local history.

**Why** The store holds only history that runs unbroken to the present, so an isolated page would hide the hole before it; paging back from the present cost a page per 50 messages at 10 requests a minute and gave up on old search results.

**Where** `apps/desktop/crates/rv-core/src/context.rs#around`; `apps/mobile/lib/contextWindow.ts`. `apps/desktop/crates/rv-ffi/src/context.rs`; `apps/mobile/ui/messageJump.ts#useJump`

**Tests** `apps/desktop/crates/rv-core/tests/context.rs`; `apps/mobile/lib/contextWindow.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'.

**Revisit** If the store learns to hold disjoint history ranges.
