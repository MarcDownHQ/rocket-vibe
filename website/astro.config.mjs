import { defineConfig } from 'astro/config';

// Served by GitHub Pages at https://marcdownhq.github.io/rocket-vibe/.
// For a custom domain: add public/CNAME, set `site` to it and `base` to '/'.
export default defineConfig({
  site: 'https://marcdownhq.github.io',
  base: '/rocket-vibe',
  trailingSlash: 'always',
  build: { format: 'directory' },
});
