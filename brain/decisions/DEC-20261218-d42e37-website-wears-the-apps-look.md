# DEC-20261218-d42e37 The showcase site wears the apps' own look, in English and French

**Kind** Rule

**Status** active

**Who** unknown, implemented in c9f3f54c8, 48203c750 and 3c8dabe14.

**When** 2026-12-07

**What** The site shows the apps as they are: the palette of `apps/mobile/ui/theme.ts`, the app icon and installer art, and a real capture of the GTK app taken by the desktop smoke run on a showcase account, never a mock-up; it is one page in English and French built from one component tree with the strings in `website/src/data/site.ts`, and its motion (sky, rocket, window tilt, sparkles) stays still under `prefers-reduced-motion`.

**Why** A showcase that draws a nicer app than the one shipped misleads the visitor; reusing the apps' own colours and a real screenshot keeps it honest and keeps it in step when the apps change, one component tree keeps the English and French pages identical, and motion must not be imposed on visitors who asked the system for less.

**Where** `website/src/data/site.ts` `website/src/layouts/Base.astro` `website/src/pages/index.astro` `website/src/pages/fr/index.astro` `website/src/components/Home.astro` `website/src/components/Hero.astro` `website/src/components/Tunnel.astro` `website/src/scripts/sky.ts` `website/src/scripts/rocket.ts` `website/src/scripts/delight.ts` `website/src/styles/global.css` `website/public/art/desktop.webp` `website/public/art/rocket.webp` `website/public/art/rocket-side.webp` `website/public/favicon.png` `website/public/icon.png`

**Tests** `.github/workflows/website.yml` type-checks and builds the site; no visual test exists

**Evidence** c9f3f54c8 and 48203c750 (2026-12-07, "a night sky around a real screenshot"), 3c8dabe14 (2026-12-07); `website/README.md` "Where things come from" names each source. Who chose the look is not recorded.

**Revisit** When the apps' palette or icon changes (refresh the site's copies), or a third site language is added.
