import { defineConfig } from 'astro/config';

export default defineConfig({
  site: 'https://rocket-vibe.marcdown.dev',
  trailingSlash: 'always',
  build: { format: 'directory' },
});
