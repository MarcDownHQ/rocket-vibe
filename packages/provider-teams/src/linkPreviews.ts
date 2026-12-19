/**
 * The link preview Teams' own clients attach to a message they send: a
 * `properties.links` entry, filled from Teams' URL preview service
 * (`<ams>/urlp/v1/url/info`), or from YouTube's oEmbed for a video. Receivers
 * draw what the message carries; they fetch nothing. Shape read on messages
 * sent by Teams' web client (2026-12-19). Mirrors the desktop's `rv-teams` send.
 */

type Doc = Record<string, unknown>;

export const HYPERLINK = 'http://schema.skype.com/HyperLink';
const PRIVATE_HOSTS = ['sharepoint.com', 'onedrive.live.com', '1drv.ms', 'office.com', 'office365.com', 'microsoft365.com', 'live.com', 'teams.microsoft.com', 'teams.cloud.microsoft', 'teams.live.com'];

/** A link anyone may preview: not a SharePoint, OneDrive, Office or Teams address, whose preview would read the tenant's files. */
export function publicLink(url: string): boolean {
  let host: string;
  try {
    host = new URL(url).hostname.toLowerCase();
  } catch {
    return false;
  }
  return !PRIVATE_HOSTS.some((h) => host === h || host.endsWith(`.${h}`));
}

/** The first public http(s) address of a draft, outside code spans and blocks. */
export function firstLink(text: string): string | null {
  const prose = text.replace(/```[\s\S]*?(?:```|$)/g, ' ').replace(/`[^`\n]*`/g, ' ');
  for (const match of prose.matchAll(/\[[^\]\n]*\]\((https?:\/\/[^\s)]+)\)|https?:\/\/[^\s<>"'`]+/gi)) {
    const url = (match[1] ?? match[0]).replace(/[.,;:!?)\]'"]+$/, '');
    try {
      const parsed = new URL(url);
      if ((parsed.protocol === 'http:' || parsed.protocol === 'https:') && publicLink(url)) return url;
    } catch {
      continue;
    }
  }
  return null;
}

/** A YouTube video's id, from a watch, short or `youtu.be` address. */
export function youtubeId(url: string): string | null {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return null;
  }
  const host = parsed.hostname.toLowerCase().replace(/^(www|m)\./, '');
  let id: string | null = null;
  if (host === 'youtu.be') id = parsed.pathname.split('/')[1] ?? null;
  else if (host === 'youtube.com' && parsed.pathname === '/watch') id = parsed.searchParams.get('v');
  else if (host === 'youtube.com') id = /^\/(?:shorts|live|embed)\/([^/]+)/.exec(parsed.pathname)?.[1] ?? null;
  return id && /^[A-Za-z0-9_-]{6,20}$/.test(id) ? id : null;
}

/** Percent-encoding as Teams writes it in a `urlp` address: lowercase hex, unreserved characters kept. */
export function teamsEncode(text: string): string {
  let out = '';
  for (const byte of new TextEncoder().encode(text)) {
    const c = String.fromCharCode(byte);
    out += /[A-Za-z0-9\-._~]/.test(c) ? c : `%${byte.toString(16).padStart(2, '0')}`;
  }
  return out;
}

/** An outside image as Teams serves it through its URL preview proxy. */
export function proxied(ams: string, url: string): string {
  return `${ams.replace(/\/+$/, '')}/urlp/v1/url/content?url=${teamsEncode(url)}`;
}

const text = (value: unknown): string | null => (typeof value === 'string' && value.trim() !== '' ? value.trim() : null);

/** The `properties.links` entry for a link the preview service described: none unless two of image, title and description are there. */
export function linkEntry(url: string, info: unknown): Doc | null {
  const doc = (info ?? {}) as Doc;
  const title = text(doc.title), thumbnail = text(doc.thumbnail), description = text(doc.description);
  if ([title, thumbnail, description].filter((x) => x !== null).length < 2) return null;
  const preview: Doc = {};
  if (thumbnail !== null) preview.previewurl = thumbnail;
  if (thumbnail !== null && doc.thumbnail_meta && typeof doc.thumbnail_meta === 'object') preview.previewmeta = doc.thumbnail_meta;
  if (title !== null) preview.title = title;
  if (description !== null) preview.description = description;
  return { '@type': HYPERLINK, itemid: '0', url, previewenabled: true, preview };
}

export type YoutubeVideo = { id: string; title: string; author: string | null };

/** A YouTube oEmbed answer as a video, none without a title. */
export function youtubeVideo(id: string, oembed: unknown): YoutubeVideo | null {
  const doc = (oembed ?? {}) as Doc;
  const title = text(doc.title);
  return title === null ? null : { id, title, author: text(doc.author_name) };
}

/** The same entry for a YouTube video, filled from YouTube's oEmbed: Teams' preview service reads no title there. */
export function youtubeEntry(url: string, video: YoutubeVideo, ams: string): Doc | null {
  return linkEntry(url, { title: video.title, description: video.author, thumbnail: proxied(ams, `https://i.ytimg.com/vi/${video.id}/mqdefault.jpg`) });
}
