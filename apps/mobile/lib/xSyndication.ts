/**
 * An X post read from X itself, when the chat server left its card empty.
 *
 * Rocket.Chat 8.5 fetches X posts with a Googlebot user agent that X refuses
 * (brain/architecture/rocket-chat-facts.md), Teams has no server-side unfurl,
 * and a Mattermost unfurl can come back empty. The card then asks X's
 * syndication endpoint, the one X's own embed widget reads
 * (`cdn.syndication.twimg.com/tweet-result`), and X's oEmbed endpoint when
 * that one refuses: the device then tells X which post was linked. Vibez and
 * WhatsApp never ask (brain/features/x-posts.md, DEC-20261219-4cf0cb).
 */

import { decodeEntities, type XPostMeta } from './linkPreview.ts';

const ENDPOINT = 'https://cdn.syndication.twimg.com/tweet-result';
/** Answers 403 to every request since December 2026 (probed 2026-12-19); oEmbed still answers. */
const OEMBED = 'https://publish.x.com/oembed';
/** Bounded so a long session does not keep every post it ever showed. */
const MAX_CACHED = 300;
const TIMEOUT_MS = 15_000;

/**
 * The `token` X's widget sends with the id. Its value is not checked today
 * (any non-empty token answers, none gets `{}`; probed 2026-10-14), but this
 * is the widget's own formula, so the request stays the widget's.
 */
export function syndicationToken(id: string): string {
  return ((Number(id) / 1e15) * Math.PI).toString(36).replace(/(0+|\.)/g, '');
}

type Json = Record<string, unknown>;
const record = (v: unknown): Json | null =>
  typeof v === 'object' && v !== null && !Array.isArray(v) ? (v as Json) : null;
const str = (v: unknown): string | null => (typeof v === 'string' && v.trim() !== '' ? v : null);
const webUrl = (v: unknown): string | null => {
  const s = str(v);
  return s !== null && /^https:\/\//.test(s) ? s : null;
};

/** `[start, end)` of a JSON pair of code-point indices. */
function span(v: unknown): [number, number] | null {
  if (!Array.isArray(v) || typeof v[0] !== 'number' || typeof v[1] !== 'number' || v[0] > v[1]) return null;
  return [v[0], v[1]];
}

/**
 * The post's text as X shows it: the `display_text_range` slice (it drops
 * leading @replies), without the media's own `t.co` link
 * (`mediaDetails[].indices`, which older posts keep inside the range), other
 * `t.co` links in their display form, then decoded.
 */
function displayText(post: Json): string | null {
  const escaped = str(post.text);
  if (escaped === null) return null;
  // X counts its indices in code points of the ESCAPED text: `&amp;` is five
  // (probed 2026-10-14), so decoding comes last.
  const points = Array.from(escaped);
  const [start, end] = span(post.display_text_range) ?? [0, points.length];
  const media = (Array.isArray(post.mediaDetails) ? post.mediaDetails : [])
    .map((m) => span(record(m)?.indices))
    .filter((r): r is [number, number] => r !== null);
  let text = points
    .filter((_, i) => i >= start && i < end && !media.some(([a, b]) => i >= a && i < b))
    .join('');
  const urls = record(post.entities)?.urls;
  if (Array.isArray(urls)) {
    for (const u of urls) {
      const short = str(record(u)?.url);
      const shown = str(record(u)?.display_url) ?? str(record(u)?.expanded_url);
      if (short !== null && shown !== null) text = text.split(short).join(shown);
    }
  }
  const out = decodeEntities(text).trim();
  return out === '' ? null : out;
}

/** The card's fields from a `tweet-result` answer, `null` if it is not a post. */
export function parseSyndication(json: unknown): XPostMeta | null {
  const post = record(json);
  if (post === null || post.__typename !== 'Tweet') return null;
  const user = record(post.user);
  const handle = str(user?.screen_name);
  // `_normal` is 48 px: the 73 px `_bigger` stays sharp at 36 dp.
  const avatar = webUrl(user?.profile_image_url_https)?.replace(/_normal(\.\w+)$/, '_bigger$1') ?? null;
  const details = Array.isArray(post.mediaDetails) ? record(post.mediaDetails[0]) : null;
  const video = details !== null && (details.type === 'video' || details.type === 'animated_gif');
  const photos = Array.isArray(post.photos) ? post.photos : [];
  const media =
    webUrl(details?.media_url_https) ?? webUrl(record(photos[0])?.url) ?? webUrl(record(post.video)?.poster);
  return {
    name: str(user?.name) ?? handle,
    handle,
    text: displayText(post),
    image: media,
    imageKind: media === null ? null : video || (details === null && record(post.video) !== null) ? 'video' : 'photo',
    avatar,
  };
}

/** The card's fields from an oEmbed answer: name, handle and text, no pictures. */
export function parseOEmbed(json: unknown): XPostMeta | null {
  const post = record(json);
  const html = str(post?.html);
  if (post === null || html === null) return null;
  const handle = /\/([A-Za-z0-9_]{1,15})\/?$/.exec(str(post.author_url) ?? '')?.[1] ?? null;
  const paragraph = /<p\b[^>]*>([\s\S]*?)<\/p>/i.exec(html)?.[1] ?? '';
  const text = decodeEntities(
    paragraph
      .replace(/<br\s*\/?>/gi, '\n')
      .replace(/<a\b[^>]*>\s*pic\.(?:x|twitter)\.com\/[^<]*<\/a>/gi, '')
      .replace(/<[^>]*>/g, ''),
  ).trim();
  return {
    name: str(post.author_name) ?? handle,
    handle,
    text: text === '' ? null : text,
    image: null,
    imageKind: null,
    avatar: null,
  };
}

async function askX(id: string, signal: AbortSignal): Promise<XPostMeta | null> {
  const response = await fetch(`${ENDPOINT}?id=${id}&token=${syndicationToken(id)}&lang=en`, { signal });
  if (response.status === 404) return null;
  if (response.ok) return parseSyndication(await response.json());
  const status = encodeURIComponent(`https://x.com/i/status/${id}`);
  const embed = await fetch(`${OEMBED}?url=${status}&omit_script=1&dnt=true`, { signal });
  if (embed.status === 404) return null;
  if (!embed.ok) throw new Error(`HTTP ${response.status}, oEmbed ${embed.status}`);
  return parseOEmbed(await embed.json());
}

const cache = new Map<string, Promise<XPostMeta | null>>();
/** After a failure, cards wait this long before asking X again about that post. */
const RETRY_MS = 60_000;
const failedAt = new Map<string, number>();

/**
 * The post `id` as X serves it, `null` when X has no such post (deleted,
 * private, unknown). Concurrent cards share one request. A failure is not
 * remembered as an answer, but the post is not asked again for `RETRY_MS`, so
 * scrolling a room while X refuses does not send a request per row.
 */
export function fetchXPost(id: string, now: number = Date.now()): Promise<XPostMeta | null> {
  const known = cache.get(id);
  if (known !== undefined) return known;
  const failed = failedAt.get(id);
  if (failed !== undefined && now - failed < RETRY_MS) return Promise.reject(new Error('X failed recently'));
  failedAt.delete(id);
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), TIMEOUT_MS);
  const request = askX(id, controller.signal)
    .catch((error: unknown) => {
      cache.delete(id);
      if (failedAt.size >= MAX_CACHED) failedAt.delete(failedAt.keys().next().value!);
      failedAt.set(id, now);
      throw error;
    })
    .finally(() => clearTimeout(timer));
  if (cache.size >= MAX_CACHED) cache.delete(cache.keys().next().value!);
  cache.set(id, request);
  return request;
}
