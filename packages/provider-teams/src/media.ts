/**
 * What a message carries beside its words: pasted pictures, GIFs, stickers,
 * video clips and files on Teams' object store, and Skype's `<URIObject>`.
 * Mirrors `rv-teams/src/media.rs`.
 */

import { decodeEntities } from './entities.ts';
import { attribute, elementEnd, isItem, nextTag, tags, type Tag } from './html.ts';
import { unescapeMarkdown } from './marks.ts';
import { htmlToMarkdown } from './translate.ts';

type Doc = Record<string, unknown>;

const GATEWAY = '.asyncgw.teams.microsoft.com';
const SKYPE_STORE = '.asm.skype.com';

/** The name a voice note is shown and saved under: Teams gives it none. */
export const VOICE = 'voice-message';
const CLIP = 'video-clip';

function safe(url: string): URL | null {
  try {
    const u = new URL(url);
    return u.protocol === 'https:' && u.username === '' && u.password === '' ? u : null;
  } catch {
    return null;
  }
}

/** The view of an object on Teams' store this url reads
 *  (`/v1/objects/<id>/views/<view>`), by the regional gateway's host or by
 *  Skype's older name for the same store. */
export function objectView(url: string): string | null {
  const u = safe(url), host = u?.hostname.toLowerCase() ?? '';
  if (u === null || !(host.endsWith(GATEWAY) || host.endsWith(SKYPE_STORE))) return null;
  return /^\/v1\/objects\/[^/]+\/views\/(.+)$/.exec(u.pathname)?.[1] ?? null;
}

/** An object of Teams' store, or a foreign image through its proxy
 *  (`/urlp/v1/url/content?url=…`, a card's logo), both read with the skype
 *  token (verified live 2026-10-24 and 2026-12-10). */
export function isTeamsImage(url: string): boolean {
  if (objectView(url) !== null) return true;
  const u = safe(url);
  return u !== null && u.hostname.toLowerCase().endsWith(GATEWAY) && u.pathname === '/urlp/v1/url/content';
}

/** Rows' attachments with each object named by Skype's host asked of the
 *  account's own gateway, the only one its token goes to. */
export function routed(attachments: string, ams: string | null): string {
  if (!ams?.startsWith('https://')) return attachments;
  return attachments.replace(/https:\/\/[a-z0-9.-]+\.asm\.skype\.com\/v1\/objects\//gi, `${ams.replace(/\/+$/, '')}/v1/objects/`);
}

/** A GIF Teams' picker inserts: an `<img>` on Giphy's media hosts. */
export function isGiphy(url: string): boolean {
  const host = safe(url)?.hostname.toLowerCase() ?? '';
  return host === 'giphy.com' || host.endsWith('.giphy.com');
}

/** A sticker of Teams' picker: a public file on one of Microsoft's CDNs. */
function isSticker(url: string): boolean {
  const u = safe(url);
  return u !== null && ['teams.public.onecdn.static.microsoft', 'statics.teams.cdn.office.net'].includes(u.hostname.toLowerCase())
    && u.pathname.startsWith('/evergreen-assets/');
}

export function image(url: string, title: string | null, width: number | null, height: number | null): Doc {
  const a: Doc = { image_url: url };
  if (title) a.title = title;
  if (width && height && width > 0 && height > 0) a.image_dimensions = { width, height };
  return a;
}

function size(tag: string, name: string): number | null {
  const digits = /^\s*(\d+)/.exec(attribute(tag, name) ?? '')?.[1];
  return digits === undefined ? null : Number(digits);
}

const read = (tag: string, name: string): string | null => {
  const value = decodeEntities(attribute(tag, name) ?? '').trim();
  return value === '' ? null : value;
};

/** The pictures, clips and files of a message's HTML, in its order; what a
 *  quoted message holds is left to its quote, emoji to the text. */
export function mediaAttachments(html: string): Doc[] {
  const out: (Doc | null)[] = [];
  let from = 0;
  for (let tag = nextTag(html, from); tag !== null; tag = nextTag(html, from)) {
    from = tag.end;
    if (tag.closing) continue;
    switch (tag.name) {
      case 'blockquote':
        if (isItem(tag.text, 'Reply') || isItem(tag.text, 'Forward')) from = elementEnd(html, tag)[1];
        break;
      case 'img': out.push(picture(tag.text)); break;
      case 'video': case 'audio': {
        const [inside, end] = elementEnd(html, tag);
        out.push(clip(tag, html.slice(tag.end, inside)));
        from = end;
        break;
      }
      case 'a': out.push(linkedObject(tag.text, html.slice(tag.end, elementEnd(html, tag)[0]))); break;
    }
  }
  return out.filter((a): a is Doc => a !== null);
}

function picture(tag: string): Doc | null {
  if (['Emoji', 'CustomEmoji', 'EmojiAsImage'].some((kind) => isItem(tag, kind))) return null;
  const src = read(tag, 'src');
  if (src === null) return null;
  const width = size(tag, 'width'), height = size(tag, 'height');
  if (isTeamsImage(src)) return image(src, null, width, height);
  const title = isSticker(src) ? read(tag, 'alt') ?? 'Sticker' : isItem(tag, 'Giphy') || isGiphy(src) ? 'GIF' : null;
  return title === null ? null : { ...image(src, title, width, height), title_link: src };
}

/** A clip recorded in Teams: `<video itemtype=".../AMSVideo" src>`, or its `<source src>`. */
function clip(tag: Tag, inside: string): Doc | null {
  const source = nextTag(inside, 0);
  const src = read(tag.text, 'src') ?? (source?.name === 'source' ? read(source.text, 'src') : null);
  if (src === null || objectView(src) === null) return null;
  return tag.name === 'audio' ? audio(src) : { video_url: src, title: CLIP };
}

export function audio(url: string): Doc {
  return { audio_url: url, title: VOICE };
}

/** A link to an object of the store, which no browser can open: the file it is. */
function linkedObject(tag: string, inside: string): Doc | null {
  const href = read(tag, 'href');
  const view = href === null ? null : objectView(href);
  if (href === null || view === null) return null;
  const label = unescapeMarkdown(htmlToMarkdown(inside)).replace(/\n/g, ' ').trim();
  return storeObject(href, view, label === '' || label.startsWith('https://') ? null : label);
}

function storeObject(url: string, view: string, name: string | null): Doc {
  const kind = view.split('/')[0] ?? '';
  if (kind === 'audio') return { audio_url: url, title: name ?? VOICE };
  if (kind === 'video') return { video_url: url, title: name ?? CLIP };
  if (kind.startsWith('img') || kind.startsWith('thumb')) return image(url, name, null, null);
  return { title: name ?? 'file', title_link: url, type: 'file' };
}

const VIEWS: Record<string, string> = { picture: 'imgo', sticker: 'imgo', video: 'video', audio: 'audio', file: 'original' };

/** Skype's media message, `<URIObject type="File.1/PDF.1" uri=…>` with an
 *  `<OriginalName v=…>`: a picture, sticker, clip, voice note or file, only its
 *  name where the media itself is out of reach. */
export function uriObject(content: string): Doc | null {
  const all = tags(content).filter((tag) => !tag.closing);
  const at = all.findIndex((tag) => tag.name === 'uriobject');
  const tag = all[at]?.text;
  if (tag === undefined) return null;
  const view = VIEWS[(read(tag, 'type') ?? '').toLowerCase().split(/[./]/)[0] ?? ''];
  if (view === undefined) return null;
  const inner = (name: string): string | null => {
    for (const t of all.slice(at + 1)) if (t.name === name && read(t.text, 'v') !== null) return read(t.text, 'v');
    return null;
  };
  const name = inner('originalname') ?? read(tag, 'alt');
  const uri = read(tag, 'uri');
  const url = uri === null || uri.includes('/views/') ? uri : `${uri.replace(/\/+$/, '')}/views/${view}`;
  if (url === null || objectView(url) === null) return name === null ? null : { title: name };
  if (view === 'imgo') return image(url, name, size(tag, 'width'), size(tag, 'height'));
  const out = storeObject(url, view, name);
  const bytes = inner('filesize');
  if (view === 'original' && bytes !== null && /^\d+$/.test(bytes)) out.size = Number(bytes);
  return out;
}
