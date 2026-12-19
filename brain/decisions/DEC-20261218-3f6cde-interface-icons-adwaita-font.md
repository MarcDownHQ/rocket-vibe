# DEC-20261218-3f6cde Interface icons are Adwaita symbolic icons, never emoji

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-10

**What** Mobile draws GNOME's Adwaita symbolic icons generated into a TrueType font and shown by Text; GTK and the web client draw the same symbolic icons and SwiftUI uses SF Symbols; emoji in content stay emoji.

**Why** Colour emoji are drawn differently by each phone maker and never take the theme's colour; a font needs no runtime dependency (react-native-svg would be one), tints like text, stays sharp and nests in a sentence.

**Where** `apps/mobile/scripts/generate-icons.mjs`; `apps/mobile/assets/fonts/RocketVibeIcons.ttf`; `apps/mobile/ui/icon.tsx#Icon`; `apps/desktop/crates/rv-gtk/src/widgets.rs#icon_tile`; `apps/web/src/icons.ts`; `apps/web/src/icons-native/*`; `apps/mobile/assets/icons/*`; `apps/mobile/ui/icons.generated.ts`.

**Tests** `.github/workflows/mobile.yml` type-checks every icon name used; `apps/mobile/ui/icons.test.ts` fails when an SVG changed without regenerating the font and table.

**Evidence** Moved from brain/decisions.md, section 'Mobile platform constraints'. Recorded in a570a173a. No dedicated test.

**Revisit** If GNOME renames or drops the symbolic icons the font is generated from.
