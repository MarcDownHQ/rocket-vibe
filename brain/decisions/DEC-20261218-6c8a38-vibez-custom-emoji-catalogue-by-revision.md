# DEC-20261218-6c8a38 The Vibez custom emoji catalogue is cached and replaced by revision

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agent in 44f935a56.

**When** 2026-10-03

**What** The desktop keeps a Vibez server's custom emoji catalogue in the account's SQLite with the revision it came with, drops it when the live state names another revision, refetches it whole, and serves an emoji image by its file id only while that id is in the current catalogue, refusing it as retired when the revision changed during the download.

**Why** The catalogue changes rarely but must show at once when it does; a revision check avoids refetching it on every connection while the revision check keeps a deleted or replaced emoji from showing a stale image.

**Where** `apps/desktop/crates/rv-core/src/native/custom_emojis.rs#refresh_emojis` `apps/desktop/crates/rv-core/src/native/custom_emojis.rs#emoji_current` `apps/desktop/crates/rv-core/src/native/store/custom_emojis.rs#invalidate_emojis`

**Tests** `apps/desktop/crates/rv-core/tests/native_custom_emojis.rs`

**Evidence** 44f935a56 (custom emoji catalogue on existing clients, 2026-10-03). The image format limits are recorded in "Animated custom emoji are GIF only". Who asked is not recorded.

**Revisit** When the catalogue grows past what a whole refetch can carry, page it by revision.
