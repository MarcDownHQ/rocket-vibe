# DEC-20261218-0df2da The web client's look is translated from GTK, not redrawn

**Kind** Rule

**Status** active

**Who** The maintainer chose GTK as the web client's visual reference (DEC-20261218-79afef); generating the theme from GTK's sources and the per-area parity sheets were the implementing agent's choice, implemented in 6eda44807 and 849c2f831.

**When** 2026-10-08

**What** `scripts/sync-design.mjs` translates the GTK stylesheet into `src/gtk.css` and extracts the login sky's twelve stars into `design.generated.ts` at every build (refusing a changed star layout); the 2026-10-12 screen audit's geometry lives in parity sheets layered over it; text uses Nunito and Baloo 2 and emoji the bundled Noto Color Emoji COLRv1 font, so every browser draws what GTK draws; generated files stay out of Prettier and CI fails when they differ from a fresh build.

**Why** One visual source keeps the two clients from drifting apart, and generating rather than copying makes a GTK change reach the web at its next build.

**Where** `apps/web/scripts/sync-design.mjs` `apps/web/src/gtk.css` `apps/web/src/design.generated.ts#STARS` `apps/web/src/sky.ts#sky` `apps/web/src/style.css` `apps/web/src/extra.css` `apps/web/src/shell-parity.css` `apps/web/src/conversation-parity.css` `apps/web/src/settings-parity.css` `apps/web/src/crypto/quote-parity.css` `apps/web/src/favicon.png` `apps/web/src/fonts-native/Noto-COLRv1.ttf` `apps/web/.prettierignore`

**Tests** `apps/web/tests/shell-parity.mjs` `apps/web/tests/conversation-parity.mjs` `apps/web/tests/visual.mjs` `.github/workflows/web-client.yml` (git diff --exit-code on gtk.css and design.generated.ts)

**Evidence** 6eda44807 (2026-10-08) introduced sync-design, gtk.css and the Noto font; 849c2f831 (2026-10-12) added the parity sheets after the screen audit (docs/WEB_GTK_SCREEN_AUDIT.md); brain/architecture/web-client.md, 'Delivery and design', notes that captures are a reference, not proof of pixel parity.

**Revisit** If GTK stops being the visual reference (shared design tokens, or another app taking the lead), or the stylesheet translation needs hand edits.
