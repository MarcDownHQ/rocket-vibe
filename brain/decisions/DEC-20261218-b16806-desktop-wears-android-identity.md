# DEC-20261218-b16806 The desktop wears the Android app's theme, typefaces and words

**Kind** Rule

**Status** active

**Who** unknown, implemented in b87b3bcc5, 4e95a95cd and 6a907af0d.

**When** 2026-09-23

**What** GTK draws the Android app's "Nuit Étoilée" theme over libadwaita's dark style, bundles Baloo 2 (titles) and Nunito (body) in the binary under their OFL licences and registers them with Pango at startup, and speaks French and English with the Android app's strings, `auto` following the desktop's language and the choice kept in the config dir.

**Why** The apps are one product: a user moving between phone and desktop finds the same look and the same words, and bundling the fonts makes the look independent of what the system has installed.

**Where** `apps/desktop/crates/rv-gtk/src/style.rs` `apps/desktop/crates/rv-gtk/src/fonts.rs` `apps/desktop/crates/rv-desktop/src/i18n.rs` `apps/desktop/crates/rv-gtk/assets/fonts/*` `apps/desktop/macos/Sources/RocketVibe/Theme.swift` `apps/desktop/macos/Sources/RocketVibeKit/Strings.swift`

**Tests** `apps/desktop/crates/rv-gtk/src/style.rs` `apps/desktop/crates/rv-gtk/src/fonts.rs`

**Evidence** Commits b87b3bcc5 (2026-09-23, libadwaita two-pane client), 4e95a95cd (2026-09-23, bundle Baloo 2 and Nunito), 6a907af0d (2026-09-24, French and English with the Android app's strings). Inline tests cover the stylesheet and the font registration; i18n has none on the GTK side.

**Revisit** If the mobile theme or typefaces change, or a third language is added.
