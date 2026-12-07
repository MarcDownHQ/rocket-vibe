# website

The showcase site for [Rocket Vibe](https://github.com/MarcDownHQ/rocket-vibe): the native chat
clients (Linux, Windows, macOS, Android) and Vibez, their server. In English and French.

Astro, built to static files and published to GitHub Pages (`.github/workflows/website.yml`) on every push to `master` that touches `website/`, and once a day.

```sh
npm run dev       # http://localhost:4321/rocket-vibe/
npm run check     # types
```

## Where things come from

- **The look** is a telephone switchboard: each network is a line on the panel, and its cord runs
  into one desk, the app. The cords take the colours of the app icon's sparkles (Vibez gets the
  horn's gradient), on the icon's night indigo; type is Unbounded, Archivo and JetBrains Mono.
- **The switchboard** in the hero (`src/components/Switchboard.astro`) is live: the cords are verlet
  ropes the pointer can brush, a light runs down a cord with each incoming message, a lamp stays lit
  while its account has unread messages, and with the network lever down what you write waits in a
  queue until it is back up.
- **Versions and download links** are read at build time from the rocket-vibe repository
  (`src/data/live.ts`): its latest `desktop-v`, `mobile-v` and `vibez-v` releases. If GitHub cannot be reached, the build falls back on
  `src/data/snapshot.json`; refresh it with `node scripts/snapshot.mjs`.
- **Copy** in both languages lives in `src/data/site.ts`.

For a custom domain, add `public/CNAME` and set `site` and `base` in `astro.config.mjs`.
