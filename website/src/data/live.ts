// Read at build time from the rocket-vibe repository: the latest release of each app.
// The deploy workflow rebuilds every day, so versions and download links follow the
// project without hand edits. When GitHub cannot be reached, the build uses
// the snapshot beside this file instead of failing.
import snapshot from './snapshot.json';

const REPO = 'MarcDownHQ/rocket-vibe';

export type Asset = { name: string; url: string };
export type Release = { version: string; date: string; url: string; assets: Asset[] };
export type Live = {
  releases: { desktop: Release; mobile: Release; vibez: Release };
  source: 'github' | 'snapshot';
};

async function fetchReleases(): Promise<Live['releases']> {
  const headers: Record<string, string> = { accept: 'application/vnd.github+json' };
  const token = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env.GITHUB_TOKEN;
  if (token) headers.authorization = `Bearer ${token}`;
  const res = await fetch(`https://api.github.com/repos/${REPO}/releases?per_page=50`, { headers });
  if (!res.ok) throw new Error(`releases: HTTP ${res.status}`);
  const list = (await res.json()) as {
    tag_name: string;
    published_at: string;
    html_url: string;
    draft: boolean;
    prerelease: boolean;
    assets: { name: string; browser_download_url: string }[];
  }[];
  const latest = (prefix: string): Release => {
    const r = list.find((x) => !x.draft && !x.prerelease && x.tag_name.startsWith(prefix));
    if (!r) throw new Error(`no ${prefix} release`);
    return {
      version: r.tag_name.slice(prefix.length),
      date: r.published_at.slice(0, 10),
      url: r.html_url,
      assets: r.assets.map((a) => ({ name: a.name, url: a.browser_download_url })),
    };
  };
  return { desktop: latest('desktop-v'), mobile: latest('mobile-v'), vibez: latest('vibez-v') };
}

let cached: Promise<Live> | undefined;

export function live(): Promise<Live> {
  cached ??= (async () => {
    try {
      return { releases: await fetchReleases(), source: 'github' as const };
    } catch (err) {
      console.warn(`[live] using the snapshot: ${(err as Error).message}`);
      return { ...(snapshot as Omit<Live, 'source'>), source: 'snapshot' as const };
    }
  })();
  return cached;
}

/** The download for a platform, found by the file name's ending in a release. */
export function pick(release: Release, ending: string): Asset | undefined {
  return release.assets.find((a) => a.name.endsWith(ending));
}
