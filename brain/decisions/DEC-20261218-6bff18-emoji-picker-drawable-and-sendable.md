# DEC-20261218-6bff18 The emoji picker offers only what can be drawn and sent

**Kind** Rule

**Status** active

**Who** unknown, implemented in d7a400d4a.

**When** 2026-09-24

**What** The GTK emoji picker hides any glyph this machine's fonts do not draw as one emoji and, for a reaction, any code the server would refuse; the server's custom emoji have their own tab and come first in a search; in the composer a pick inserts at the cursor and keeps the picker open, for a reaction one pick closes it.

**Why** A box or a split sequence in the picker sends something the user did not see, and Rocket.Chat's `chat.react` accepts only the codes of its `emoji.list` or a custom emoji, so an unfiltered pick would be refused.

**Where** `apps/desktop/crates/rv-gtk/src/emoji_picker.rs`

**Tests** `.github/workflows/desktop.yml`

**Evidence** Commit d7a400d4a (2026-09-24, composer completion, emoji picker and drafts). brain/architecture/rocket-chat-facts.md fact on `chat.react` accepted codes (probed 2026-10-07/08). No dedicated test; the desktop workflow builds the crate and runs its tests.

**Revisit** If the app bundles an emoji font, or the server accepts any Unicode emoji.
