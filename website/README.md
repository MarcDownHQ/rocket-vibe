# website

The showcase site for [Rocket Vibe](https://github.com/MarcDownHQ/rocket-vibe): the native chat
clients (Linux, Windows, macOS, Android) and Vibez, their server. In English and French.

Astro, built to static files. CI (`.github/workflows/website.yml`) checks and builds it on every push that touches `website/`; it is not published anywhere.

```sh
npm run dev       # http://localhost:4321/rocket-vibe/
npm run check     # types
```

## Where things come from

- **The look** is the app's own night: the indigo, pink, lilac and lagoon of
  `apps/mobile/ui/theme.ts`, the sparkles of its icon and the installer's art. The headline wears
  the stripes of the unicorn-horn rocket, the scroll bar at the top is the Windows installer's
  rainbow (`apps/desktop/data/windows/installer`), drawn live as a ribbon that waves and shimmers
  behind a 3D horn
  (`src/scripts/rocket.ts`) that spins and burns with the scroll speed and turns around when you
  scroll back up, and the footer rocket is
  the splash icon. Type is Bricolage Grotesque, with JetBrains Mono for code.
- **The sky** (`src/scripts/sky.ts`) is one canvas behind the whole page: stars and sparkles in
  parallax, the comets that carry the hero's messages from each network into the app, and the
  sparkle bursts. It dims while the offline section has the network down.
- **The screenshot** (`public/art/desktop.webp`) is a real capture of the GTK app, taken with
  `apps/desktop/scripts/smoke.sh` against the local test Rocket.Chat, on a showcase account whose
  rooms and messages were posted for it.
- **The offline section** (`src/components/Tunnel.astro`) is driven by the scroll: the network
  drops, what you write waits with a clock, then everything leaves and the room catches up.
- **Developer mode** (`src/scripts/unlock.ts`): the Konami code (keys, or swipes and two taps on a
  touch screen) or nine clicks on the header's rocket, the apps' own gesture, show Slack,
  Microsoft Teams and WhatsApp, which the apps keep behind the same kind of unlock. The choice is
  kept on the device until "Hide experimental networks".
- **Small replies to the visitor** (`src/scripts/delight.ts`): the app window leans toward the
  pointer, a click on the sky or a download button sheds sparkles, and the theme switch spreads
  from its button.
- **Versions and download links** are read at build time from the rocket-vibe repository
  (`src/data/live.ts`): its latest `desktop-v`, `mobile-v` and `vibez-v` releases. If GitHub cannot be reached, the build falls back on
  `src/data/snapshot.json`; refresh it with `node scripts/snapshot.mjs`.
- **Copy** in both languages lives in `src/data/site.ts`.

Published at https://rocket-vibe.marcdown.dev, the assets-only Cloudflare Worker `rocket-vibe-website`
(`wrangler.jsonc`). `.github/workflows/website.yml` deploys it from `master` and rebuilds it every
day, so the versions follow the releases; `npx wrangler deploy` after a build does it by hand.
