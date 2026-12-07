// Refreshes src/data/snapshot.json, the copy the build falls back on when GitHub is out of reach.
// Run: node scripts/snapshot.mjs   (GITHUB_TOKEN is used when set)
import { writeFile } from 'node:fs/promises';

const REPO = 'MarcDownHQ/rocket-vibe';
const headers = { accept: 'application/vnd.github+json' };
if (process.env.GITHUB_TOKEN) headers.authorization = `Bearer ${process.env.GITHUB_TOKEN}`;

const list = await (await fetch(`https://api.github.com/repos/${REPO}/releases?per_page=50`, { headers })).json();
const latest = (prefix) => {
  const r = list.find((x) => !x.draft && !x.prerelease && x.tag_name.startsWith(prefix));
  return {
    version: r.tag_name.slice(prefix.length),
    date: r.published_at.slice(0, 10),
    url: r.html_url,
    assets: r.assets.map((a) => ({ name: a.name, url: a.browser_download_url })),
  };
};

const snapshot = {
  releases: { desktop: latest('desktop-v'), mobile: latest('mobile-v'), vibez: latest('vibez-v') },
};
await writeFile(new URL('../src/data/snapshot.json', import.meta.url), JSON.stringify(snapshot, null, 2) + '\n');
console.log(`snapshot: desktop ${snapshot.releases.desktop.version}, mobile ${snapshot.releases.mobile.version}, vibez ${snapshot.releases.vibez.version}`);
