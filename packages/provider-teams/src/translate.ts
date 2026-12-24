/**
 * Teams into the store's rows: the aggregator's chats and channels as rooms
 * and read states, the chat service's messages (HTML) as the markdown the
 * renderer reads, emotions as reactions. Mirrors
 * `crates/rv-teams/src/translate.rs`.
 */

import { shortcodeOfUnicode, unicodeOfShortcode } from '@rocket-vibe/provider-api/emojis';
import { GROUP_MENTION, groupMention } from '@rocket-vibe/provider-api/mentions';
import type { LocalMessage, LocalRoom, LocalSubscription } from '@rocket-vibe/provider-api/rows';
import type { MemberPage, RoomMember } from '@rocket-vibe/provider-api/provider';
import { listedCards } from './cards.ts';
import { TEAMS_EMOTICONS } from './emoticons.generated.ts';
import { decodeEntities } from './entities.ts';
import { attribute, elementEnd, isItem, nextTag, tagEnd, tagName, tags } from './html.ts';
import { UNSUPPORTED, UNSUPPORTED_CARD, event, neverShown, readKind, recorder, row, type Content } from './kinds.ts';
import { BLANK, BOLD, CODE, FENCE, ITALIC, QUOTE_OFF, QUOTE_ON, STRIKE, freshLine, guard, lastShown, mark, plain, settle, unescapeMarkdown, verbatim } from './marks.ts';
import { image, isTeamsImage, mediaAttachments, objectView, routed } from './media.ts';
import { NOTES_CREATED } from './notes.ts';

export { isGiphy, isTeamsImage } from './media.ts';

type Doc = Record<string, unknown>;

/** A message id: the conversation and the server id, which is only unique within it. */
export function messageId(conversation: string, id: string): string {
  return `${conversation}/${id}`;
}

/** The message's link in Teams itself. */
export function permalink(rid: string, msgId: string): string {
  const server = splitId(msgId)?.server ?? msgId;
  const segment = (s: string) => encodeURIComponent(s).replace(/%3A/gi, ':').replace(/%40/g, '@');
  return `https://teams.microsoft.com/l/message/${segment(rid)}/${segment(server)}`;
}

/** The message a reply quotes, from the `[ ](<link>) text` the composer sends:
 *  the app's `?msg=<rid>/<id>` permalink or a Teams message link of this room. */
export function replyTarget(rid: string, text: string): { server: string; rest: string } | null {
  const match = /^\s*\[ ?\]\((https?:\/\/[^)\s]+)\)\s*/.exec(text);
  if (!match) return null;
  const link = match[1];
  let server: string | null = null;
  try {
    const msg = new URL(link).searchParams.get('msg');
    const split = msg === null ? null : splitId(msg);
    if (split && split.rid === rid) server = split.server;
  } catch { return null; }
  if (server === null) {
    const last = link.split('/').pop() ?? '';
    if (/^\d+$/.test(last) && permalink(rid, last) === link) server = last;
  }
  return server === null ? null : { server, rest: text.slice(match[0].length) };
}

/** The quote a Teams reply starts with, as Teams' clients write it and as
 *  `convert` reads it back: the quoted message's id, author, time and preview. */
export function replyQuote(original: Doc, directory: TeamsDirectory): string | null {
  const id = str(original, 'id');
  if (id === null || !/^\d+$/.test(id)) return null;
  const mri = mriOf(str(original, 'from') ?? '');
  const name = str(original, 'imdisplayname') ?? directory.shown(mri);
  const html = str(original, 'content') ?? '';
  const own = html.includes('</blockquote>') ? html.slice(html.lastIndexOf('</blockquote>') + '</blockquote>'.length) : html;
  const preview = decodeEntities(own.replace(/<[^>]*>/g, ' ')).split(/\s+/).filter(Boolean).join(' ');
  const esc = (v: string) => v.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  return `<blockquote itemscope="" itemtype="http://schema.skype.com/Reply" itemid="${id}"><strong itemprop="mri" itemid="${esc(mri)}">${esc(name)}</strong><span itemprop="time" itemid="${id}"></span><p itemprop="preview">${esc(preview)}</p></blockquote>`;
}

/** The `properties.qtdMsgs` row of a reply to `original`, by which Teams'
 *  clients go from the quote to the message. */
export function quotedRow(original: Doc): Doc | null {
  const id = str(original, 'id'), from = str(original, 'from');
  return id !== null && /^\d+$/.test(id) && from !== null ? { messageId: id, sender: mriOf(from), time: Number(id) } : null;
}

export function splitId(id: string): { rid: string; server: string } | null {
  const at = id.lastIndexOf('/');
  if (at <= 0) return null;
  const server = id.slice(at + 1);
  return /^\d+$/.test(server) ? { rid: id.slice(0, at), server } : null;
}

export function str(v: unknown, key: string): string | null {
  const value = (v as Doc | null)?.[key];
  return typeof value === 'string' && value !== '' ? value : null;
}

/** An id Teams sends as a string or a number. */
function idOf(v: unknown, key = 'id'): string | null {
  return str(v, key) ?? (int(v, key) !== null ? String(int(v, key)) : null);
}

/** A number Teams sends as a string or a number. */
export function int(v: unknown, key: string): number | null {
  const value = (v as Doc | null)?.[key];
  const n = typeof value === 'number' ? value : typeof value === 'string' ? Number(value) : NaN;
  return Number.isFinite(n) ? n : null;
}

function instant(v: unknown, key: string): number | null {
  const raw = str(v, key);
  if (!raw) return null;
  const at = Date.parse(raw);
  return Number.isFinite(at) ? at : null;
}

/** The MRI at the end of a `from` contact link, or the MRI itself. */
export function mriOf(from: string): string {
  return from.slice(from.lastIndexOf('/') + 1);
}

/** The conversation a pushed or listed resource belongs to: the resource
 *  itself when it is one, else its `/conversations/` or `/threads/` link. */
export function conversationOf(resource: unknown): string | null {
  const id = str(resource, 'id');
  const link = id !== null && /^(19|48):/.test(id) ? id : str(resource, 'conversationLink') ?? str(resource, 'conversationid');
  if (!link) return null;
  const tail = /^.*\/(?:conversations|threads)\/(.*)$/s.exec(link)?.[1];
  if (tail === undefined && link.includes('://')) return null;
  const conversation = (tail === undefined ? link.split(';')[0] : tail.split(/[;/?]/)[0]) ?? '';
  let decoded = conversation;
  try {
    decoded = decodeURIComponent(conversation);
  } catch {
    /* kept as sent */
  }
  if (decoded.startsWith('19:teamsstream_notes_')) return SELF_CHAT;
  return decoded || null;
}

/** My chat with myself, Teams' "(You)" chat: a `streamofnotes` thread the chat
 *  service lists as `48:notes` (its `originalThreadId` a
 *  `19:teamsstream_notes_…@thread.v2`, probed 2026-12-19). Mirrors `SELF_CHAT`. */
export const SELF_CHAT = '48:notes';

export function rootOf(resource: unknown, id: string): string | null {
  const root = str(resource, 'conversationLink')?.split(';messageid=')[1];
  return root && root !== id && /^\d+$/.test(root) ? root : null;
}

function properties(raw: unknown): Doc | null | undefined {
  return (raw as Doc | null | undefined)?.properties as Doc | null | undefined;
}

/** A property Teams writes as a JSON string or as the value itself. */
function json(value: unknown): unknown {
  if (typeof value !== 'string') return value;
  try { return JSON.parse(value) as unknown; } catch { return null; }
}

/** The rows of a property Teams writes as a JSON string or as an array. */
function jsonRows(from: unknown, key: string): Doc[] {
  const rows = json((from as Doc | null | undefined)?.[key]);
  return Array.isArray(rows) ? (rows as Doc[]) : [];
}

/** Teams' classic reactions by the shortcodes the other servers give their glyphs. */
const CLASSIC: readonly (readonly [string, string])[] = [
  ['like', '+1'], ['heart', 'heart'], ['laugh', 'laughing'], ['surprised', 'open_mouth'], ['angry', 'angry'],
];

let emoticonRows: { id: string; glyph: string; points: string; tones: boolean }[] | null = null;

/** Teams' reaction ids and their glyphs, named (`launch`) or carrying their
 *  code points (`1f389_partypopper`), in the order of Microsoft's reference
 *  table, flagged when it lists skin tones for the id (`emoticons.generated.ts`). */
function emoticonTable(): { id: string; glyph: string; points: string; tones: boolean }[] {
  if (emoticonRows === null) {
    emoticonRows = [];
    for (const line of TEAMS_EMOTICONS.split('\n')) {
      const [id, points, tones] = line.split('\t');
      if (!id || !points) continue;
      const codes = points.split('-').map((p) => parseInt(p, 16));
      emoticonRows.push({ id, glyph: String.fromCodePoint(...codes), points: codes.filter((c) => c !== 0xfe0f).join('-'), tones: tones === 't' });
    }
  }
  return emoticonRows;
}

function emoticon(id: string): string | null {
  return emoticonTable().find((row) => row.id === id)?.glyph ?? null;
}

/** The glyph of a `<codepoints>_<name>` key's codepoints, `1f62d` or `1f44d-1f3fb`. */
function codepoints(key: string): string | null {
  const cut = key.indexOf('_');
  if (cut <= 0) return null;
  const points = key.slice(0, cut).split('-').map((hex) => (/^[0-9a-f]+$/i.test(hex) ? parseInt(hex, 16) : NaN));
  if (points.some((p) => !Number.isFinite(p) || p > 0x10ffff)) return null;
  return String.fromCodePoint(...points);
}

/** The shortcode a reaction key shows as: a classic key (`like`), a key
 *  carrying its codepoints (`1f62d_loudlycrying`) or a Teams emoticon id, by its
 *  glyph's standard shortcode, else the glyph itself; else the key's name, a
 *  tenant's own emoji (`<name>;0-frc-d4-<hash>`) by the name it was given. */
export function reactionCode(reaction: string): string {
  if (reaction.includes(';')) return reaction.slice(0, reaction.indexOf(';'));
  const key = reaction;
  const classic = CLASSIC.find(([k]) => k === key);
  if (classic) return classic[1];
  const toned = /^(.+)-tone([1-5])$/.exec(key);
  const stem = toned?.[1] ?? key;
  const name = stem.split('_').slice(1).join('_') || stem;
  const base = emoticon(stem) ?? codepoints(stem) ?? emoticon(name);
  const glyph = base !== null && toned ? withTone(base, Number(toned[2])) : base;
  return glyph !== null ? shortcodeOfUnicode(glyph) ?? glyph : name;
}

/** A glyph in skin tone 1 to 5: the modifier follows the person, the first
 *  emoji of a joined sequence (🧑🏽‍💻), not the sequence. */
function withTone(glyph: string, tone: number): string {
  const [person = '', ...rest] = [...glyph];
  return person + String.fromCodePoint(0x1f3fa + tone) + rest.join('').replace(/^\uFE0F/, '');
}

/** The key a shortcode (or a glyph with none) is sent as: the first id
 *  Microsoft's table gives its glyph (`like` before `yes`, `smile` before
 *  `50th_smile`), and for a skin tone the first one listed with tones, with a
 *  `-tone<n>` suffix (👍🏼 is `yes-tone2`). Null for a glyph Teams has no
 *  reaction for. */
export function reactionKey(shortcode: string): string | null {
  const code = shortcode.replace(/^:|:$/g, '');
  const glyph = unicodeOfShortcode(code) ?? (/[^\x00-\x7f]/.test(code) ? code : null);
  if (glyph === null) return null;
  const points = [...glyph].map((c) => c.codePointAt(0) ?? 0).filter((c) => c !== 0xfe0f);
  const isTone = (c: number) => c >= 0x1f3fb && c <= 0x1f3ff;
  const [tone = 0, ...more] = points.filter(isTone);
  const toned = tone !== 0 && more.length === 0 && points.length > 1;
  const wanted = (toned ? points.filter((c) => !isTone(c)) : points).join('-');
  const key = emoticonTable().find((row) => (!toned || row.tones) && row.points === wanted)?.id;
  if (key === undefined) return null;
  return toned ? `${key}-tone${tone - 0x1f3fa}` : key;
}

/** A call as its two events tell it, by the `<callId>` both carry: the message
 *  that started it, and its length once it is over. */
type Call = { start?: string; seconds?: string };

/** People named by MRI: display names from messages, members and profiles;
 *  with the calls whose start or end was read. */
export class TeamsDirectory {
  /** The gateway to Teams' object store the account's token is for. */
  ams: string | null = null;
  private readonly calls = new Map<string, Call>();
  private readonly names = new Map<string, string>();
  private readonly listeners = new Set<() => void>();

  remember(mri: string, name: string): void {
    const clean = name.trim();
    if (!mri || !clean || this.names.get(mri) === clean) return;
    if (clean.includes(':') && mri.toLowerCase().endsWith(clean.toLowerCase())) return;
    this.names.set(mri, clean);
    for (const fn of this.listeners) fn();
  }

  name(mri: string): string | null {
    return this.names.get(mri) ?? null;
  }

  shown(mri: string): string {
    return this.names.get(mri) ?? mri;
  }

  /** The MRI known under this display name, only when exactly one carries it:
   *  a search hit names its author but gives no MRI. */
  mriFor(name: string): string | null {
    let found: string | null = null;
    for (const [mri, who] of this.names) {
      if (who !== name) continue;
      if (found !== null) return null;
      found = mri;
    }
    return found;
  }

  /** The name of the person a mention token (`mentionToken`) stands for. */
  byToken(token: string): string | null {
    for (const [mri, name] of this.names) if (mentionToken(mri) === token) return name;
    return null;
  }

  /** The MRI a mention token stands for, among the people known. */
  mriOfToken(token: string): string | null {
    for (const mri of this.names.keys()) if (mentionToken(mri) === token) return mri;
    return null;
  }

  /** `token → name` for every person known, the mentions' labels. */
  mentionNames(): ReadonlyMap<string, string> {
    const out = new Map<string, string>();
    for (const [mri, name] of this.names) {
      const token = mentionToken(mri);
      if (token !== null) out.set(token, name);
    }
    return out;
  }

  learn(raw: unknown): void {
    const from = str(raw, 'from'), name = str(raw, 'imdisplayname');
    if (from && name) this.remember(mriOf(from), name);
  }

  /** Learns the calls a page of messages starts and ends: in a chat the end
   *  names its start by the call's id only. */
  learnCalls(raw: readonly unknown[]): void {
    for (const m of raw) {
      const id = idOf(m);
      const call = str(m, 'messagetype') === 'Event/Call' && !deleted(m) ? callEvent(m) : null;
      if (id === null || call === null || call.callId === null) continue;
      const known = this.call(call.callId);
      this.calls.set(call.callId, call.seconds === null ? { ...known, start: id } : { ...known, seconds: call.seconds });
    }
  }

  /** The id of a call this message ends without telling which message started
   *  it, when none read so far did. */
  startlessCall(raw: unknown): string | null {
    if (str(raw, 'messagetype') !== 'Event/Call' || deleted(raw)) return null;
    const call = callEvent(raw);
    if (call === null || call.seconds === null || call.callId === null || callRoot(raw, str(raw, 'id') ?? '') !== null) return null;
    return this.call(call.callId).start === undefined ? call.callId : null;
  }

  callStarted(callId: string, start: string): void {
    this.calls.set(callId, { ...this.call(callId), start });
  }

  call(callId: string): Call {
    return this.calls.get(callId) ?? {};
  }

  displayNames(): ReadonlyMap<string, string> {
    return this.names;
  }

  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }
}

export { decodeEntities };

/** A person a message mentions, from its `properties.mentions`: Teams writes
 *  one `<span itemtype=".../Mention" itemid=N>` per word of the name. */
export type Mentioned = { item: string; mri: string; group: MentionedGroup | null };

/** A mention of several people at once: the whole chat, under the sender's own
 *  word ("Tout le monde"), or a team, a channel or a tag, under its name. */
export type MentionedGroup = 'everyone' | 'named';

/** The word a mention of everyone in a group chat is typed as, and the name it is sent with. */
export const EVERYONE = 'Everyone';

/** `properties.mentions`, a JSON string or an array of `{itemid, mri, displayName}`. */
export function mentionsOf(raw: unknown): Mentioned[] {
  return jsonRows(properties(raw), 'mentions').flatMap((m) => {
    const item = str(m, 'itemid') ?? (int(m, 'itemid') !== null ? String(int(m, 'itemid')) : null);
    const mri = str(m, 'mri');
    const type = str(m, 'mentionType');
    const group = type === 'everyone' ? 'everyone' : type === 'team' || type === 'channel' || type === 'tag' ? 'named' : null;
    return item !== null && mri !== null ? [{ item, mri, group }] : [];
  });
}

/** The token a mention is written as, `@<object id>`: one word the renderer
 *  reads whole, which `TeamsDirectory.byToken` names back. */
export function mentionToken(mri: string): string | null {
  const token = mri.split(':').pop() ?? '';
  return /^[A-Za-z0-9-]+$/.test(token) ? token : null;
}

/** `text` with each `@<token>` a person stands behind spelled `@<name>`, and
 *  each group mention without its marks. */
export function spellMentions(text: string, name: (token: string) => string | null): string {
  return text.replace(GROUP_MENTION, '@$1').replace(/@([A-Za-z0-9-]+)/g, (whole, token: string) => {
    const full = name(token);
    return full === null ? whole : `@${full}`;
  });
}

/** `text` as an edit shows it: each mention token spelled `@<name>` when that
 *  name names nobody else, so the edit sends it back as the same mention.
 *  Mirrors `Directory::editable`. */
export function editableText(text: string, mentions: ReadonlyMap<string, string>): string {
  const counts = new Map<string, number>();
  for (const name of mentions.values()) counts.set(name, (counts.get(name) ?? 0) + 1);
  return spellMentions(text, (token) => {
    const name = mentions.get(token);
    return name !== undefined && counts.get(name) === 1 ? name : null;
  });
}

/** `text` as copying it gives: people by name, and no backslash the words
 *  never had. */
export function copiedText(text: string, mentions: ReadonlyMap<string, string>): string {
  return unescapeMarkdown(spellMentions(text, (token) => mentions.get(token) ?? null));
}

/** Learns the people a message mentions, by the names its spans give. */
export function learnMentioned(raw: unknown, directory: TeamsDirectory): void {
  for (const [mri, name] of body(raw).people) if (directory.name(mri) === null) directory.remember(mri, name);
}

/** A reply's quote, `<blockquote itemtype=".../Reply" itemid=<message id>>`, or
 *  a forwarded message, `<blockquote itemtype=".../Forward">` holding its HTML,
 *  the rest in `properties.originalMessageContext`. */
export type Quoted = {
  id: string | null; author: string | null; authorMri: string | null; ts: number | null; text: string;
  /** The conversation a forwarded message comes from. */
  room?: string;
  deleted?: boolean;
  attachments?: Doc[];
};

/** What some clients write for an author they do not know. */
const NO_NAME = 'Display Name';

function quoted(open: string, inner: string): Quoted {
  const quote: Quoted = { id: attribute(open, 'itemid'), author: null, authorMri: null, ts: null, text: '' };
  const parts = /<([a-z0-9]+)([^>]*)>([\s\S]*?)<\/\1\s*>/gi;
  for (let m = parts.exec(inner); m !== null; m = parts.exec(inner)) {
    const prop = attribute(m[2] ?? '', 'itemprop');
    const body = m[3] ?? '';
    if (prop === 'mri') {
      quote.authorMri = attribute(m[2] ?? '', 'itemid');
      const name = unescapeMarkdown(htmlToMarkdown(body));
      quote.author = name === '' || name === NO_NAME ? null : name;
    } else if (prop === 'time') {
      const ts = Number(attribute(m[2] ?? '', 'itemid'));
      quote.ts = Number.isFinite(ts) ? ts : null;
    } else if (prop === 'preview') quote.text = htmlToMarkdown(body);
  }
  return withFiles(quote, mediaAttachments(inner));
}

function withFiles(quote: Quoted, attachments: Doc[]): Quoted {
  if (attachments.length > 0) quote.attachments = [...quote.attachments ?? [], ...attachments];
  return quote;
}

/** A message's forwarded ones completed by their contexts: `originalMessageContext`
 *  for the first, `originalMessageContext1` and on for the next ones. */
function withContexts(raw: unknown, quotes: Quoted[]): void {
  quotes.filter((quote) => quote.room !== undefined).forEach((quote, at) => {
    const context = json(properties(raw)?.[`originalMessageContext${at === 0 ? '' : at}`]);
    if (context === null || typeof context !== 'object') return;
    const sender = str(context, 'originalSender');
    quote.id = idOf(context, 'messageId');
    quote.authorMri = sender === null ? null : mriOf(sender);
    quote.ts = int(context, 'originalSentTime') ?? instant(context, 'originalSentTime');
    quote.room = str(context, 'originalThreadId') ?? '';
    quote.deleted = (context as Doc).isDeleted === true;
    const title = decodeEntities(str(context, 'subject') ?? '').trim();
    if (title !== '') quote.text = `**${title}**\n\n${quote.text}`.trimEnd();
    withFiles(quote, sharedFiles(jsonRows(context, 'files')));
    withFiles(quote, listedCards(jsonRows(context, 'cards'), quote.text));
  });
}

/** Teams' message HTML, as markdown with the replies it quotes set apart and
 *  the people mentioned by token, with the name their spans spelled. */
export type Converted = { text: string; quotes: Quoted[]; people: [string, string][] };

/**
 * Teams' message HTML to markdown: paragraphs, breaks, emphasis, code, links,
 * lists, quotes, mentions (`@Name`) and emoji (`alt`). Scripts, styles and
 * remote images are dropped; a reply's quote is left out.
 */
export function htmlToMarkdown(html: string): string {
  return convert(html, []).text;
}

/** `htmlToMarkdown`, with the replies quoted apart and the mentions whose
 *  person `mentions` names as `@<token>`; the words of one person's name,
 *  one span each, make one mention. */
export function convert(html: string, mentions: readonly Mentioned[]): Converted {
  return convertWithReplies(html, mentions);
}

/** What `convert` has written and where it stands. */
class Writer {
  out = '';
  /** Where the current line's list or heading marker ends. */
  line = 0;
  readonly lists: (number | null)[] = [];
  link: string | null = null;
  linkStart = 0;
  pre = false;
  readonly spans: ({ at: number; who: Mentioned | undefined } | null)[] = [];
  lastMention: { from: number; end: number; mri: string; name: string } | null = null;
  /** The paragraph holds a non-breaking space, which gives it a line's height. */
  spaced = false;
  table: Table | null = null;
  heading = 0;
  readonly people: [string, string][] = [];

  fresh(): boolean {
    return this.out === '' || freshLine(this.out, this.line);
  }

  /** Ends the line, when something is written on it. */
  newLine(): void {
    if (this.out !== '' && !this.out.endsWith('\n')) this.out += '\n';
  }

  /** Starts a block on a line of its own. */
  block(): void {
    if (!this.fresh()) this.out += '\n';
  }

  mark(kind: 0 | 1 | 2 | 3, closing: boolean): void {
    if (!this.pre) this.out += mark(kind, closing);
  }

  /** Drops what was written past `length`. */
  cut(length: number): void {
    this.out = this.out.slice(0, length);
    this.linkStart = Math.min(this.linkStart, length);
    this.line = Math.min(this.line, length);
    for (const span of this.spans) if (span) span.at = Math.min(span.at, length);
    if (this.lastMention !== null && this.lastMention.end > length) this.lastMention = null;
  }

  /** Text between tags. Outside a code block, HTML whitespace collapses: the
   *  source's line breaks and indentation are layout, not text, and none
   *  starts a line but an indentation of non-breaking spaces. */
  text(text: string): void {
    if (text === '') return;
    if (this.pre) {
      this.out += verbatim(decodeEntities(text));
      return;
    }
    const decoded = decodeEntities(text, '\u00a0');
    const words = decoded.split(/\s+/).filter(Boolean);
    if (words.length === 0 && decoded.includes('\u00a0')) this.spaced = true;
    if (this.fresh()) {
      const indent = (/^\s*/.exec(decoded)?.[0] ?? '').replace(/[^\u00a0]/g, '');
      if (indent.length > 1 && words.length > 0 && this.table === null) this.out += indent;
    } else if (/^\s/.test(decoded) && !/^\s?$/.test(lastShown(this.out))) this.out += ' ';
    else if (this.lastMention?.end === this.out.length && /^[\p{L}\p{N}_-]/u.test(words[0] ?? '')) this.out += ' ';
    this.out += guard(words.join(' '));
    if (words.length > 0 && /\s$/.test(decoded)) this.out += ' ';
  }

  /** The end of a paragraph: one of a non-breaking space alone is a blank line. */
  endParagraph(): void {
    if (this.spaced && this.fresh() && this.table === null) {
      this.newLine();
      this.out += BLANK;
    }
    this.spaced = false;
  }

  /** A table's tags; true when nothing else reads this one. */
  tableTag(name: string, closing: boolean): boolean {
    const table = this.table;
    const cell = name === 'td' || name === 'th';
    if (table === null) {
      if (name === 'table' && !closing) this.table = { start: this.out.length, rows: [], row: null, cell: null, depth: 0 };
    } else if (name === 'table') {
      if (!closing) table.depth += 1;
      else if (table.depth > 0) table.depth -= 1;
      else {
        this.endTable();
        return true;
      }
    } else if (table.depth > 0) {
      if (cell || name === 'tr') this.out += ' ';
    } else if (name === 'tr') endRow(table, this.out);
    else if (cell) {
      endCell(table, this.out);
      if (!closing) table.cell = this.out.length;
    }
    return false;
  }

  endTable(): void {
    if (this.table === null) return;
    const rendered = finishTable(this.table, this.out);
    this.cut(this.table.start);
    this.out += rendered;
    this.table = null;
  }

  endLink(): void {
    const href = this.link;
    if (href === null) return;
    this.link = null;
    const start = this.linkStart;
    const label = this.out.slice(start).replace(/[\n\ufde0]/g, ' ');
    const words = plain(label).trim();
    this.cut(start);
    if (words === '' || words === href) this.out += linkTarget(href);
    else {
      const kept = balanced(words, '[', ']') ? label : label.replace(/\[/g, '(').replace(/\]/g, ')');
      this.out += `[${kept.trim()}](${linkTarget(href)})`;
    }
  }

  endMention(at: number, mri: string, group: MentionedGroup | null): void {
    const word = plain(this.out.slice(at)).trim();
    this.cut(at);
    const token = group === null ? mentionToken(mri) : null;
    let name = word;
    const last = this.lastMention;
    if (last !== null && last.mri === mri && plain(this.out.slice(last.end)).trim() === '') {
      this.cut(last.from);
      if (token !== null) this.people.pop();
      name = `${last.name} ${word}`;
    }
    if (/[\p{L}\p{N}._-]$/u.test(lastShown(this.out))) this.out += ' ';
    const from = this.out.length;
    if (token !== null) {
      this.out += `@${token}`;
      this.people.push([mri, name]);
    } else if (group !== null) this.out += groupMention(guard(group === 'everyone' ? EVERYONE : name));
    else this.out += `@${guard(name)}`;
    this.lastMention = { from, end: this.out.length, mri, name };
  }
}

export function balanced(text: string, open: string, close: string): boolean {
  let depth = 0;
  for (const c of text) {
    depth += c === open ? 1 : c === close ? -1 : 0;
    if (depth < 0) return false;
  }
  return depth === 0;
}

/** A link's address as a markdown link holds it: no space, and parentheses in
 *  pairs only. */
function linkTarget(href: string): string {
  const target = href.split(/\s+/).filter(Boolean).join('%20');
  return balanced(target, '(', ')') ? target : target.replace(/\(/g, '%28').replace(/\)/g, '%29');
}

function convertWithReplies(html: string, mentions: readonly Mentioned[], reply?: (block: string | null) => void): Converted {
  const w = new Writer();
  const quotes: Quoted[] = [];
  let rest = html;
  let drawn = true;
  for (;;) {
    const start = rest.indexOf('<');
    if (start < 0) break;
    w.text(rest.slice(0, start));
    rest = rest.slice(start);
    if (rest.startsWith('<!--')) {
      const end = rest.indexOf('-->');
      rest = end < 0 ? '' : rest.slice(end + 3);
      continue;
    }
    const end = tagEnd(rest);
    if (end < 0) { rest = ''; break; }
    const element = rest;
    const tag = rest.slice(1, end);
    rest = rest.slice(end + 1);
    const closing = tag.startsWith('/');
    const name = tagName(tag);
    if (w.tableTag(name, closing)) continue;
    switch (name) {
      case 'script': case 'style': case 'video': case 'audio':
        if (!closing) {
          const close = rest.toLowerCase().indexOf(`</${name}`);
          rest = close < 0 ? '' : rest.slice(close);
        }
        break;
      case 'br': w.out += '\n'; break;
      case 'hr':
        if (w.table === null) {
          w.block();
          w.out += '---\n';
        }
        break;
      case 'p': case 'div':
        if (!closing) {
          if (w.pre) break;
          w.endParagraph();
          w.block();
          drawn = !isItem(tag, 'CodeBlockEditor');
        } else if (name === 'p') {
          if (drawn) w.endParagraph();
          w.spaced = false;
          drawn = true;
          w.out += '\n';
        } else {
          w.endParagraph();
          if (w.pre || !w.fresh() || w.out.endsWith(BLANK)) w.out += '\n';
        }
        break;
      case 'b': case 'strong': w.mark(BOLD, closing); break;
      case 'i': case 'em': w.mark(ITALIC, closing); break;
      case 's': case 'strike': case 'del': w.mark(STRIKE, closing); break;
      case 'code': w.mark(CODE, closing); break;
      case 'pre': case 'codeblock':
        if (closing !== w.pre) break;
        w.pre = !closing;
        if (!closing) {
          w.out += `\n${FENCE}\n`;
          rest = rest.replace(/^\r?\n/, '');
        } else {
          const code = w.out.replace(/[\r\n]+$/, '');
          w.out = code.endsWith(FENCE) ? `${w.out}${FENCE}\n` : `${code}\n${FENCE}\n`;
        }
        break;
      case 'blockquote':
        if (!closing && isItem(tag, 'Reply')) {
          const close = rest.toLowerCase().indexOf('</blockquote');
          quotes.push(quoted(tag, close < 0 ? rest : rest.slice(0, close)));
          rest = close < 0 ? '' : rest.slice(close);
          const end = rest.indexOf('>');
          rest = end < 0 ? '' : rest.slice(end + 1);
          reply?.(end < 0 ? null : element.slice(0, element.length - rest.length));
        } else if (!closing && isItem(tag, 'Forward')) {
          const open = nextTag(element, 0);
          if (open === null) break;
          const [inside, end] = elementEnd(element, open);
          const forwarded = element.slice(open.end, inside);
          quotes.push(withFiles({ id: null, author: null, authorMri: null, ts: null, text: htmlToMarkdown(forwarded), room: '' }, mediaAttachments(forwarded)));
          rest = element.slice(end);
        } else if (w.table !== null) w.out += ' ';
        else if (!closing) w.out += `\n${QUOTE_ON}`;
        else {
          w.newLine();
          w.out += `${QUOTE_OFF}\n`;
        }
        break;
      case 'h1': case 'h2': case 'h3': case 'h4': case 'h5': case 'h6':
        if (w.table !== null) w.out += ' ';
        else if (!closing) {
          w.newLine();
          w.heading = w.out.length;
          w.out += `${'#'.repeat(Number(name[1]))} `;
          w.line = w.out.length;
        } else {
          if (plain(w.out.slice(w.line)).trim() === '') w.cut(w.heading);
          w.out += '\n';
        }
        break;
      case 'ul': case 'ol':
        if (closing) {
          w.lists.pop();
          w.out += w.lists.length === 0 ? '\n\n' : '\n';
        } else {
          if (w.lists.length === 0 && w.out !== '') w.out += '\n';
          const first = /^\s*\d+\s*$/.test(attribute(tag, 'start') ?? '') ? Number(attribute(tag, 'start')) : 1;
          w.lists.push(name === 'ol' ? first : null);
        }
        break;
      case 'li':
        if (!closing) {
          w.newLine();
          const top = w.lists.length - 1;
          const n = w.lists[top] ?? null;
          w.out += '  '.repeat(Math.max(0, top)) + (n === null ? '- ' : `${n}. `);
          if (n !== null) w.lists[top] = n + 1;
          w.line = w.out.length;
        }
        break;
      case 'a':
        if (closing) w.endLink();
        else {
          const href = decodeEntities(attribute(tag, 'href') ?? '');
          const open = objectView(href) === null ? null : nextTag(element, 0);
          if (open !== null) {
            rest = element.slice(elementEnd(element, open)[1]);
            break;
          }
          w.link = /^https?:\/\//.test(href) ? href : null;
          w.linkStart = w.out.length;
        }
        break;
      case 'span':
        if (!closing) {
          const item = attribute(tag, 'itemid');
          w.spans.push(isItem(tag, 'Mention') ? { at: w.out.length, who: mentions.find((m) => m.item === item) } : null);
        } else {
          const span = w.spans.pop();
          if (span) w.endMention(span.at, span.who?.mri ?? '', span.who?.group ?? null);
        }
        break;
      case 'img': case 'customemoji': {
        const alt = closing ? null : attribute(tag, 'alt');
        if (alt === null) break;
        if (name === 'customemoji' || isItem(tag, 'CustomEmoji')) w.out += `:${decodeEntities(alt).replace(/^:+|:+$/g, '')}:`;
        else if (isItem(tag, 'Emoji') || isItem(tag, 'EmojiAsImage')) w.out += guard(decodeEntities(alt));
        break;
      }
    }
  }
  w.text(rest);
  w.endTable();
  return { text: settle(w.out), quotes, people: w.people };
}

/** An HTML table being read: its rows so far, the row and cell open, and the
 *  tables nested in it, whose cells stay text of the enclosing cell. */
type Table = { start: number; rows: string[][]; row: string[] | null; cell: number | null; depth: number };

function endCell(table: Table, out: string): void {
  if (table.cell === null) return;
  const text = out.slice(table.cell).split(FENCE).join('').split(/\s+/).filter(Boolean).join(' ').replace(/\|/g, '\\|');
  (table.row ??= []).push(text);
  table.cell = null;
}

function endRow(table: Table, out: string): void {
  endCell(table, out);
  if (table.row !== null && table.row.length > 0) table.rows.push(table.row);
  table.row = null;
}

/** The table as a GFM pipe table, its first row the header. */
function finishTable(table: Table, out: string): string {
  endRow(table, out);
  const width = Math.max(0, ...table.rows.map((r) => r.length));
  if (width === 0) return '';
  const line = (cells: string[]) => `| ${Array.from({ length: width }, (_, i) => cells[i] ?? '').join(' | ')} |\n`;
  return `\n\n${table.rows.map((row, i) => line(row) + (i === 0 ? `|${' --- |'.repeat(width)}\n` : '')).join('')}\n`;
}

/** A message's text, under the post's subject in bold when it has one. */
export function bodyText(raw: unknown): string {
  return body(raw).text;
}

export function isHtml(raw: unknown): boolean {
  const kind = str(raw, 'messagetype') ?? '';
  return kind.startsWith('RichText') || kind === 'Collaborate' || kind === 'Embed' || (str(raw, 'contenttype') ?? '').toLowerCase() === 'html';
}

export function replyHtml(raw: unknown): string | null {
  if ((raw as Doc | null)?.content === undefined) return null;
  const content = str(raw, 'content') ?? '';
  const replies: (string | null)[] = [];
  if (isHtml(raw) && content.includes('/Reply')) {
    convertWithReplies(content, [], block => replies.push(block));
  }
  return replies.includes(null) ? null : replies.join('');
}

/** `bodyText` with the replies the message quotes and the people it mentions. */
export function body(raw: unknown): Converted {
  const content = str(raw, 'content') ?? '';
  const converted = isHtml(raw) ? convert(content, mentionsOf(raw)) : { text: decodeEntities(content).trim(), quotes: [], people: [] };
  withContexts(raw, converted.quotes);
  const title = subject(raw);
  const text = title === null ? converted.text : converted.text === '' ? `**${title}**` : `**${title}**\n\n${converted.text}`;
  return { ...converted, text };
}

/** A reply's quote, or a forwarded message, as the quote attachment the
 *  timeline renders, with its link where this conversation holds it. */
function quoteAttachment(conversation: string, quote: Quoted, directory: TeamsDirectory): Doc {
  const author = (quote.authorMri !== null ? directory.name(quote.authorMri) : null) ?? quote.author;
  const here = quote.room === undefined || quote.room === conversation;
  const out: Doc = { text: quote.text, message_link: quote.id !== null && here ? permalink(conversation, quote.id) : '' };
  if (quote.deleted && quote.text === '') out.native_unavailable = true;
  if (quote.attachments) out.attachments = quote.attachments;
  if (author !== null) out.author_name = author;
  if (quote.ts !== null) out.ts = quote.ts;
  return out;
}

/** A channel post's subject, the title Teams shows above it: the chat
 *  service's `properties.subject`, or `subject` where the aggregator or a
 *  rebuilt entry carries it. */
export function subject(raw: unknown): string | null {
  const title = str((raw as Doc | null | undefined)?.properties, 'subject') ?? str(raw, 'subject');
  const clean = title === null ? '' : decodeEntities(title).trim();
  return clean === '' ? null : clean;
}

export function postDraft(title: string, body: string): string {
  return '\u2063**' + title.trim().replace(/[\r\n]/g, ' ') + '**\n\n' + body;
}

export function postParts(text: string): { title: string; body: string } | null {
  const match = /^\u2063?\*\*([^\r\n]*)\*\*(?:\n\n|$)/.exec(text);
  return match ? { title: match[1]!, body: text.slice(match[0].length) } : null;
}

export function outgoingPost(rid: string, thread: string | null, text: string) {
  return thread === null && isChannel(rid) && text.startsWith('\u2063') ? postParts(text) : null;
}

/** An edited text without the subject `bodyText` put in front of it: the
 *  subject stays the message's own property. */
export function withoutSubject(raw: unknown, text: string): string {
  const title = subject(raw);
  const head = title === null ? null : `**${title}**`;
  return head !== null && text.startsWith(head) ? text.slice(head.length).replace(/^\n+/, '') : text;
}

export function deleted(raw: unknown): boolean {
  return (int((raw as Doc)?.properties, 'deletetime') ?? 0) > 0;
}

function tagValue(xml: string, tag: string): string | null {
  const start = xml.indexOf(`<${tag}>`);
  if (start < 0) return null;
  const from = start + tag.length + 2;
  const end = xml.indexOf(`</${tag}>`, from);
  return end < 0 ? null : xml.slice(from, end);
}

/** Whether a conversation is a team's channel, not a chat. */
export function isChannel(rid: string): boolean {
  return rid.endsWith('@thread.tacv2') || rid.endsWith('@thread.skype');
}

/** A chat between two people. */
export function isOneOnOne(rid: string): boolean {
  return rid.endsWith('@unq.gbl.spaces');
}

/** Someone added to, or removed from, a chat (not a channel). */
export const CHAT_ADDED = 'rv-chat-added';
export const CHAT_REMOVED = 'rv-chat-removed';
/** Someone joining, or leaving, a meeting's chat by themselves. */
const CHAT_JOINED = 'rv-chat-joined';
const CHAT_LEFT = 'rv-chat-left';
const CHAT_INVITED = 'rv-chat-invited';

function tagValues(xml: string, tag: string): string[] {
  const out: string[] = [];
  const open = `<${tag}>`, close = `</${tag}>`;
  let at = 0;
  for (;;) {
    const start = xml.indexOf(open, at);
    if (start < 0) break;
    const end = xml.indexOf(close, start + open.length);
    if (end < 0) break;
    out.push(xml.slice(start + open.length, end).trim());
    at = end + close.length;
  }
  return out;
}

type Activity = { type: string; text: string | null };

/** Someone joining or leaving a meeting's chat (`ThreadActivity/MemberJoined`
 *  and `MemberLeft`), whose content is JSON: `{initiator, members: [{id, friendlyname}]}`. */
function joinedEvent(content: string): { initiator: string; members: { mri: string; name: string | null }[] } | null {
  const read = json(content.trim());
  const rows = (read as Doc | null)?.members;
  if (!Array.isArray(rows)) return null;
  const members = rows.flatMap((m) => {
    const id = str(m, 'id');
    return id === null ? [] : [{ mri: mriOf(id), name: str(m, 'friendlyname') }];
  });
  return { initiator: mriOf(str(read, 'initiator') ?? '') || (members[0]?.mri ?? ''), members };
}

function joined(rid: string, content: string, added: boolean, directory: TeamsDirectory): Activity | null {
  const read = joinedEvent(content);
  if (read === null) return null;
  for (const { mri, name } of read.members) if (name !== null && directory.name(mri) === null) directory.remember(mri, name);
  const targets = read.members.map((m) => m.mri);
  if (!isChannel(rid) && !isOneOnOne(rid) && targets.every((t) => t.toLowerCase() === read.initiator.toLowerCase())) {
    return targets.length > 0 ? { type: added ? CHAT_JOINED : CHAT_LEFT, text: null } : null;
  }
  return membersChanged(rid, read.initiator, targets, added, directory);
}

/** A membership event: a channel's wording, or a chat's. In a chat, people
 *  adding themselves (a chat being created) and a one-to-one's members are
 *  not shown, as in Teams. */
function membership(rid: string, content: string, added: boolean, directory: TeamsDirectory): Activity | null {
  let targets = tagValues(content, 'target');
  if (targets.length === 0) targets = tagValues(content, 'id');
  return membersChanged(rid, (tagValue(content, 'initiator') ?? '').trim(), targets, added, directory);
}

function membersChanged(rid: string, by: string, all: string[], added: boolean, directory: TeamsDirectory): Activity | null {
  const initiator = by.toLowerCase(), channel = isChannel(rid);
  const targets = channel ? all : all.filter((t) => t.toLowerCase() !== initiator);
  if (!channel) {
    if (isOneOnOne(rid) || targets.length === 0) return null;
  } else if (targets.length > 0 && targets.every((t) => t.toLowerCase() === initiator)) {
    return { type: added ? 'uj' : 'ul', text: null };
  }
  const text = targets.length ? targets.map((m) => directory.shown(m)).join(', ') : null;
  const type = channel ? (added ? 'au' : 'ru') : added ? CHAT_ADDED : CHAT_REMOVED;
  return { type, text };
}

/** The file types Teams blocks by default ("Weaponizable file protection in
 *  Microsoft Teams", learn.microsoft.com, 2026-12-03). A tenant may turn it off
 *  or keep its own list, which the chat service does not tell. */
const BLOCKED_EXTENSIONS: ReadonlySet<string> = new Set([
  'ace', 'ani', 'apk', 'app', 'appx', 'arj', 'bat', 'cab', 'cmd', 'com', 'deb', 'dex', 'dll', 'docm', 'elf', 'exe', 'hta', 'img', 'iso', 'jar', 'jnlp', 'kext', 'lha', 'lib', 'library', 'lnk', 'lzh', 'macho', 'msc', 'msi', 'msix', 'msp', 'mst', 'pif', 'ppa', 'ppam', 'reg', 'rev', 'scf', 'scr', 'sct', 'sys', 'uif', 'vb', 'vbe', 'vbs', 'vxd', 'wsc', 'wsf', 'wsh', 'xll', 'xz', 'z',
]);

/** The extension of a file name Teams would block, lower-cased. Mirrors `blocked_extension`. */
export function blockedExtension(name: string): string | null {
  const cut = name.lastIndexOf('.');
  if (cut < 0) return null;
  const extension = name.slice(cut + 1).toLowerCase();
  return BLOCKED_EXTENSIONS.has(extension) ? extension : null;
}

/** A message Teams blocked, as the event that says so: `rv-blocked-file` for a
 *  file of a type the tenant does not permit (`policyViolation.violationType`
 *  `wft`), its content emptied and the file named only by `properties.atp`'s
 *  `URL`, else `rv-blocked`. Mirrors `blocked` in rv-teams (probed 2026-12-19). */
function blocked(raw: unknown): Activity | null {
  const props = properties(raw);
  const violation = json(props?.policyViolation);
  if (violation === null || typeof violation !== 'object' || Array.isArray(violation)) return null;
  let names = jsonRows(props, 'files').map((f) => str(f, 'fileName') ?? str(f, 'title')).filter((n): n is string => !!n);
  if (names.length === 0) {
    names = jsonRows(props, 'atp')
      .map((a) => str(a, 'URL'))
      .filter((u): u is string => !!u)
      .map((u) => {
        const last = u.split(/[?#]/)[0]?.split('/').pop() ?? '';
        try { return decodeURIComponent(last); } catch { return last; }
      })
      .filter((n) => n !== '');
  }
  const type = str(violation, 'violationType') === 'wft' ? 'rv-blocked-file' : 'rv-blocked';
  return { type, text: names.length > 0 ? names.join(', ') : null };
}

/** People invited who join once they accept; nobody named, nothing shown, as
 *  in Teams. */
function invited(content: string): Activity | null {
  const names = decodeEntities(tagValue(content, 'friendlynames') ?? '').split(',').map((name) => name.trim()).filter((name) => name !== '');
  return names.length > 0 ? { type: CHAT_INVITED, text: names.join(', ') } : null;
}

function system(rid: string, raw: unknown, directory: TeamsDirectory): Activity | null {
  const kind = str(raw, 'messagetype')?.replace(/^ThreadActivity\//, '');
  if (!kind || kind === str(raw, 'messagetype')) return null;
  const content = str(raw, 'content') ?? '';
  switch (kind) {
    case 'AddMember': return membership(rid, content, true, directory);
    case 'DeleteMember': return membership(rid, content, false, directory);
    case 'MemberJoined': return joined(rid, content, true, directory);
    case 'MemberLeft': return joined(rid, content, false, directory);
    case 'ConsentInvites': return invited(content);
    case 'PictureUpdate': return { type: 'room_changed_avatar', text: null };
    case 'TopicUpdate': {
      const value = tagValue(content, 'value');
      return { type: 'room_changed_topic', text: value === null ? null : decodeEntities(value) };
    }
    case 'FileAdd': {
      if (tagValue(content, 'subtype')?.toLowerCase() !== 'loopthread') return null;
      const uri = tagValue(content, 'uri');
      return { type: NOTES_CREATED, text: uri === null ? null : decodeEntities(uri) };
    }
    default: return null;
  }
}

/** Emotions Teams keeps beside the reactions that are none: following a post
 *  and acknowledging it. */
const NOT_REACTIONS: ReadonlySet<string> = new Set(['follow', 'acks']);

type ReactionKey = { key: string; users: string[] };

/** A message's reaction keys, each with the MRIs of its people, once each. */
function reactionKeys(raw: unknown): ReactionKey[] {
  return jsonRows(properties(raw), 'emotions').flatMap((emotion) => {
    const key = str(emotion, 'key');
    if (key === null || NOT_REACTIONS.has(key)) return [];
    const users: string[] = [];
    for (const user of Array.isArray(emotion.users) ? emotion.users : []) join(users, str(user, 'mri'));
    return users.length > 0 ? [{ key, users }] : [];
  });
}

function join(users: string[], mri: string | null): void {
  if (mri !== null && !users.some((known) => known.toLowerCase() === mri.toLowerCase())) users.push(mri);
}

/** A reaction code without variation selectors: two that differ only there draw the same. */
const bareCode = (code: string) => code.replace(/\uFE0F/g, '');

/** Teams has several keys for one glyph (`smilerobot`, `coolrobot` and
 *  `sadrobot` are all 🤖): those that show the same are one reaction, of all
 *  their people. */
function reactions(raw: unknown, directory: TeamsDirectory): string | null {
  const shown = new Map<string, { code: string; users: string[] }>();
  for (const { key, users } of reactionKeys(raw)) {
    const code = reactionCode(key);
    const known = shown.get(bareCode(code));
    if (known) for (const mri of users) join(known.users, mri);
    else shown.set(bareCode(code), { code, users });
  }
  if (shown.size === 0) return null;
  return JSON.stringify(Object.fromEntries([...shown.values()].map(({ code, users }) => [`:${code}:`, { usernames: users.map((m) => directory.shown(m)) }])));
}

/** The keys to put on or take off a message for my reaction `code`, `key`
 *  being the one it is sent as on a message without it (null when Teams has
 *  none). Adding joins the key that already shows as this reaction, the one
 *  with most people (the first on a tie), so that Teams counts them together,
 *  and sends nothing when one of them is mine. Removing takes off every such
 *  key of mine, and where none is listed as mine, all of them. Null for a
 *  reaction Teams has not and the message does not carry. */
export function reactionChange(raw: unknown, code: string, key: string | null, me: string, add: boolean): string[] | null {
  const wanted = bareCode(key === null ? code.replace(/^:|:$/g, '') : reactionCode(key));
  const same = reactionKeys(raw).filter((row) => bareCode(reactionCode(row.key)) === wanted);
  if (same.length === 0) return key === null ? null : [key];
  const mine = same.filter((row) => row.users.some((mri) => mri.toLowerCase() === me.toLowerCase()));
  if (!add) return (mine.length > 0 ? mine : same).map((row) => row.key);
  return mine.length > 0 ? [] : [same.reduce((most, row) => (row.users.length > most.users.length ? row : most)).key];
}

/** A url Graph can resolve through `/shares`: a SharePoint or OneDrive host.
 *  Teams shared files live there; AMS media (call recordings) does not, so it
 *  is never offered as a download that would fail. */
export function isGraphShare(url: string): boolean {
  try {
    const host = new URL(url).hostname.toLowerCase();
    return host.endsWith('.sharepoint.com') || host.endsWith('.sharepoint-df.com') || host === '1drv.ms';
  } catch {
    return false;
  }
}

/** The shared file's own address on SharePoint or OneDrive. Office documents
 *  also carry their viewer page (`/_layouts/15/Doc.aspx?sourcedoc=...`), which
 *  Graph `/shares` cannot resolve: the file's path (`objectUrl`) comes first.
 *  Mirrors `shared_file_url` in the desktop core. */
export function sharedFileUrl(f: Doc): string | null {
  const info = f?.fileInfo as Doc | undefined;
  const candidates = [str(f, 'objectUrl'), str(info, 'fileUrl'), str(f, 'fileUrl'), str(info, 'shareUrl')]
    .filter((u): u is string => u !== null && isGraphShare(u));
  return candidates.find((u) => !u.includes('/_layouts/')) ?? candidates[0] ?? null;
}

/** A message's attachments in the renderer's RC shape: the pictures, clips and
 *  files its HTML holds, then its shared files. Mirrors `file_attachments` in
 *  `rv-teams`. */
export function fileAttachments(raw: unknown): string | null {
  const out = ownAttachments(raw);
  return out.length > 0 ? JSON.stringify(out) : null;
}

function ownAttachments(raw: unknown): Doc[] {
  return [...mediaAttachments(str(raw, 'content') ?? ''), ...sharedFiles(jsonRows(properties(raw), 'files'))];
}

/** The files of a `properties.files`, each with its preview image when Teams
 *  keeps one on its object store. One on SharePoint or OneDrive is downloaded
 *  through Graph's `/shares`; of any other the app shows the name, a link where
 *  it has one. */
function sharedFiles(files: readonly Doc[]): Doc[] {
  return files.flatMap((f) => {
    const out: Doc[] = [];
    const named = str(f, 'title') ?? str(f, 'filename') ?? str(f, 'fileName');
    const preview = f?.filePreview as Doc | undefined;
    const previewUrl = str(preview, 'previewUrl');
    const previewed = previewUrl !== null && isTeamsImage(previewUrl);
    if (previewed) out.push(image(previewUrl, named, int(preview, 'previewWidth'), int(preview, 'previewHeight')));
    const url = sharedFileUrl(f);
    if (url === null) {
      const kept = previewed ? null : elsewhere(f, named);
      return kept === null ? out : [...out, kept];
    }
    const name = named ?? 'file';
    if (/^(pasted-image|image-collee)-.+\.(?:png|jpe?g)$/i.test(name)) return previewed ? out : [...out, { image_url: url }];
    const a: Doc = { title: name, title_link: url, type: 'file' };
    const size = int(f?.fileInfo, 'fileSize') ?? int(f, 'size');
    if (size !== null) a.size = size;
    return [...out, a];
  });
}

/** A file kept outside SharePoint and OneDrive: its name, opened in the browser. */
function elsewhere(f: Doc, name: string | null): Doc | null {
  const info = f?.fileInfo;
  const url = [str(f, 'objectUrl'), str(info, 'fileUrl'), str(f, 'fileUrl'), str(info, 'shareUrl')].find((u) => u?.startsWith('https://')) ?? null;
  if (url !== null && objectView(url) !== null) return { title: name ?? 'file', title_link: url, type: 'file' };
  const title = name ?? url;
  return title === null ? null : url === null ? { title } : { title, title_link: url };
}

/** A meeting a channel post announces (`properties.meeting`): its title and its
 *  time, which joins it, struck through once it is cancelled. */
function meeting(raw: unknown): Doc | null {
  const read = json(properties(raw)?.meeting);
  if (read === null || typeof read !== 'object') return null;
  const info = (read as Doc).scheduledmeetinginfo;
  const cancelled = (info as Doc | null | undefined)?.isCancelled === true || (str(read, '@type')?.endsWith('Cancelled') ?? false);
  const title = decodeEntities(str(read, 'meetingtitle') ?? '').trim();
  const start = localTime(info, 'startTime'), end = localTime(info, 'endTime');
  const when = start === null ? '' : end === null ? start.join(' ') : `${start.join(' ')} - ${end[0] === start[0] ? end[1] : end.join(' ')}`;
  if (title === '' && when === '') return null;
  const join = cancelled ? null : str(read, 'meetingJoinUrl');
  const link = join?.startsWith('https://') ? join : null;
  const text = when === '' ? link ?? '' : cancelled ? `~~${when}~~` : link !== null ? `[${when}](${link})` : when;
  return { title: `${cancelled ? '🚫' : '📅'} ${title}`.trim(), ...(text === '' ? {} : { text }) };
}

/** A time as the device's own date and hour. */
function localTime(v: unknown, key: string): [string, string] | null {
  const at = instant(v, key);
  if (at === null) return null;
  const date = new Date(at), two = (n: number) => String(n).padStart(2, '0');
  return [`${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`, `${two(date.getHours())}:${two(date.getMinutes())}`];
}

/** What a call event (`Event/Call`) tells: the call, and its length in seconds
 *  (empty when untold) once it is over. */
function callEvent(raw: unknown): { callId: string | null; seconds: string | null } | null {
  const content = str(raw, 'content') ?? '';
  const legacy = tags(content).find((tag) => tag.name === 'partlist' && !tag.closing);
  const listed = (attribute(legacy?.text ?? '', 'type') ?? '').toLowerCase();
  const event = tagValue(content, 'callEventType')?.toLowerCase()
    ?? (listed === 'started' ? 'callstarted' : listed === 'ended' || listed === 'missed' ? 'callended' : '');
  const ended = content.includes('<ended/>') || event === 'callended';
  if (!ended && event !== 'callstarted') return null;
  const seconds = [...content.matchAll(/<duration>\s*(\d+(?:\.\d+)?)\s*<\/duration>/g)].map((m) => Math.floor(Number(m[1])));
  const callId = tagValue(content, 'callId')?.trim();
  return { callId: callId ? callId : null, seconds: !ended ? null : seconds.length > 0 ? String(Math.max(...seconds)) : '' };
}

/** The message a channel call's end replies to: its start. */
function callRoot(raw: unknown, id: string): string | null {
  const parent = idOf(raw, 'parentMessageId');
  return rootOf(raw, id) ?? (parent !== null && parent !== id && /^\d+$/.test(parent) ? parent : null);
}

/**
 * A Teams call (`Event/Call`) as the call message kChat's and Slack's calls
 * also become. Its start (`callStarted`) is a running call whose call id is
 * its conversation: Join opens the conversation in Teams (`channelLink` /
 * `chatLink`), where the running call is joined. Its end is a separate event,
 * in a channel a reply on the start, in a chat tied to it by the `<callId>`
 * both carry, carrying each participant's `<duration>`: it is drawn in the start's place (the start's id and time, a
 * Teams message id being its arrival time), and being newer it replaces the
 * running card whichever arrives first. Mirrors `call_card` in
 * `crates/rv-teams/src/translate.rs`.
 */
function callMessage(conversation: string, raw: unknown, id: string, directory: TeamsDirectory): LocalMessage | null {
  directory.learnCalls([raw]);
  const read = callEvent(raw);
  if (read === null) return null;
  const at = instant(raw, 'originalarrivaltime') ?? instant(raw, 'composetime') ?? Number(id);
  if (!Number.isFinite(at)) return null;
  directory.learn(raw);
  const author = mriOf(str(raw, 'from') ?? '');
  const known = read.callId === null ? {} : directory.call(read.callId);
  const seconds = read.seconds ?? known.seconds ?? null;
  const ended = seconds !== null;
  const start = read.seconds === null ? null : callRoot(raw, id) ?? known.start ?? null;
  const root = rootOf(raw, id);
  return {
    id: messageId(conversation, start ?? id),
    rid: conversation,
    text: seconds ?? '',
    ts: start !== null ? Number(start) : at,
    authorId: author,
    authorName: directory.shown(author),
    systemType: ended ? 'videoconf-ended' : 'videoconf',
    threadId: !ended && root ? messageId(conversation, root) : null,
    threadCount: 0,
    threadLast: null,
    threadShown: false,
    editedAt: null,
    md: null,
    attachments: null,
    reactions: null,
    urls: null,
    callId: ended ? null : messageId(conversation, id),
    encryptedRaw: null,
    pinned: false,
    starred: null,
    updatedAt: Math.max(at, int(raw, 'version') ?? 0),
  };
}

/** A channel's page in Teams, where its running call shows a Join. */
export function channelLink(channel: string, name: string, group: string, tenant: string): string {
  const query = new URLSearchParams({ groupId: group, tenantId: tenant });
  return `https://teams.microsoft.com/l/channel/${encodeURIComponent(channel)}/${encodeURIComponent(name)}?${query}`;
}

/** A channel call's join page in Teams: the thread, the call's start message
 *  and its organizer, the starter. Mirrors `meetup_link` in the desktop core. */
export function meetupLink(thread: string, message: string, tenant: string, organizer: string): string {
  const context = new URLSearchParams({ context: JSON.stringify({ Tid: tenant, Oid: organizer }) });
  return `https://teams.microsoft.com/l/meetup-join/${thread.replaceAll(':', '%3a').replaceAll('@', '%40')}/${message}?${context}`;
}

/** The AAD object id of an `8:orgid:` MRI. */
export function objectId(mri: string): string | null {
  return mri.startsWith('8:orgid:') && mri.length > 8 ? mri.slice(8) : null;
}

/** The people a chat's call rings: its members but me and the bots. */
export function callPeople(me: string, chat: Doc): string[] {
  const members = Array.isArray(chat.members) ? (chat.members as Doc[]) : [];
  return members
    .map((m) => str(m, 'mri'))
    .filter((m): m is string => m !== null && m.toLowerCase() !== me.toLowerCase() && objectId(m) !== null);
}

/** Teams' link that starts a call with these people (their sign-in names), the
 *  Microsoft sign-in pre-filled with mine when the window has to pass it. */
export function callLink(users: readonly string[], hint: string | null): string | null {
  if (users.length === 0) return null;
  const query = new URLSearchParams({ users: users.join(',') });
  if (hint?.includes('@')) query.set('login_hint', hint);
  return `https://teams.microsoft.com/l/call/0/0?${query}`;
}

const MICROSOFT_WEB = ['microsoft.com', 'cloud.microsoft', 'microsoftonline.com', 'live.com', 'office.com', 'office.net', 'msauth.net', 'msftauth.net', 'skype.com', 'teams.microsoft.us', 'microsoft'];

/** Where a Teams call screen may go: Microsoft's own https pages (Teams' web
 *  app, its CDNs and the Microsoft sign-in) and their blobs. Mirrors
 *  `call_allowed` in `crates/rv-teams/src/translate.rs`. */
export function callAllowed(url: string): boolean {
  if (url === 'about:blank' || url === 'about:srcdoc') return true;
  const target = url.startsWith('blob:') ? url.slice(5) : url;
  const m = /^https:\/\/([^/?#:@]+)(?:[/?#]|$)/i.exec(target);
  if (m === null) return false;
  const host = m[1]!.toLowerCase();
  return MICROSOFT_WEB.some((d) => host === d || host.endsWith(`.${d}`));
}

/** A chat's page in Teams, where its running call shows a Join. */
export function chatLink(chat: string, tenant: string): string {
  return `https://teams.microsoft.com/l/chat/${encodeURIComponent(chat)}/conversations?${new URLSearchParams({ tenantId: tenant })}`;
}

/** Who a message is from. A thread event (`ThreadActivity/*`) comes from the
 *  conversation itself: its `<initiator>` is the person, and a conversation id
 *  never stands for one. Mirrors `actor` in `crates/rv-teams/src/translate.rs`. */
export function actor(raw: unknown): string {
  const from = mriOf(str(raw, 'from') ?? '');
  const event = (str(raw, 'messagetype') ?? '').startsWith('ThreadActivity/');
  const content = str(raw, 'content') ?? '';
  const initiator = event ? joinedEvent(content)?.initiator ?? tagValue(content, 'initiator')?.trim() ?? '' : recorder(raw) ?? '';
  if (initiator !== '') return initiator;
  return from.startsWith('19:') ? '' : from;
}

/** The people a page of messages names that the directory does not know
 *  yet: reactors, authors, quoted ones too, and thread events' people, `me`
 *  left out. */
export function unknownPeople(raw: readonly unknown[], directory: TeamsDirectory, me: string): string[] {
  const out: string[] = [];
  const add = (mri: string | null | undefined) => {
    const m = (mri ?? '').trim();
    if (m.startsWith('8:') && m !== me && directory.name(m) === null && !out.includes(m)) out.push(m);
  };
  for (const m of raw) {
    for (const { users } of reactionKeys(m)) users.forEach(add);
    add(actor(m));
    const content = str(m, 'content') ?? '';
    if ((str(m, 'messagetype') ?? '').startsWith('ThreadActivity/')) tagValues(content, 'target').forEach(add);
    else if (content.includes('/Reply') || content.includes('/Forward')) for (const quote of body(m).quotes) add(quote.authorMri);
  }
  return out;
}

/** The name of a thread event's unknown actor. */
const SOMEONE = 'Someone';

/** An ordinary message: its text, the messages it quotes or forwards, then its
 *  meeting, pictures, files and cards. One of nothing the app can draw says so. */
function drawn(conversation: string, raw: unknown, directory: TeamsDirectory): Content {
  const { text, quotes, people } = body(raw);
  for (const [mri, name] of people) if (directory.name(mri) === null) directory.remember(mri, name);
  const forwarded = new Set(quotes.flatMap((q) => (q.room === undefined ? [] : q.attachments ?? [])).map((file) => JSON.stringify(file)));
  const announced = meeting(raw);
  const cards = jsonRows(properties(raw), 'cards');
  const attachments = [
    ...quotes.map((q) => quoteAttachment(conversation, q, directory)),
    ...(announced === null ? [] : [announced]),
    ...ownAttachments(raw).filter((file) => !forwarded.has(JSON.stringify(file))),
    ...listedCards(cards, text),
  ];
  if (text.trim() === '' && attachments.length === 0) return event(cards.length > 0 ? UNSUPPORTED_CARD : UNSUPPORTED);
  return row(text, attachments);
}

/** One chat service message, or null for a kind the app does not show. */
export function toMessage(conversation: string, raw: unknown, directory: TeamsDirectory): LocalMessage | null {
  const id = idOf(raw);
  const kind = str(raw, 'messagetype') ?? '';
  if (id === null || deleted(raw)) return null;
  if (kind === 'Event/Call') return callMessage(conversation, raw, id, directory);
  directory.learn(raw);
  const activity = blocked(raw) ?? system(conversation, raw, directory);
  if (activity === null && kind.startsWith('ThreadActivity/')) return null;
  const read: Content = activity !== null ? event(activity.type, activity.text) : readKind(conversation, raw);
  const content = read.shows === 'body' ? drawn(conversation, raw, directory) : read;
  if (content.shows === 'nothing' || content.shows === 'body') return null;
  const ts = instant(raw, 'originalarrivaltime') ?? instant(raw, 'composetime') ?? Number(id);
  if (!Number.isFinite(ts)) return null;
  const author = actor(raw);
  const edited = int(properties(raw), 'edittime');
  const root = rootOf(raw, id);
  const named = content.shows === 'event' ? content : null;
  const attachments = content.shows === 'read' && content.attachments.length > 0 ? routed(JSON.stringify(content.attachments), directory.ams) : null;
  return {
    id: messageId(conversation, id),
    rid: conversation,
    text: content.shows === 'read' ? content.text : content.param,
    ts,
    authorId: author,
    authorName: author === '' ? SOMEONE : directory.shown(author),
    systemType: named?.type ?? null,
    threadId: root ? messageId(conversation, root) : null,
    threadCount: 0,
    threadLast: null,
    threadShown: false,
    editedAt: edited && edited > 0 && named === null ? edited : null,
    md: null,
    attachments,
    reactions: reactions(raw, directory),
    urls: null,
    callId: null,
    encryptedRaw: null,
    pinned: properties(raw)?.pinned != null,
    starred: null,
    updatedAt: Math.max(edited && edited > 0 ? edited : ts, int(raw, 'version') ?? 0),
  };
}

/** A short profile row (middle tier `fetchShortProfile`) as the profile card's
 *  fields. A missing row still yields the name we already learned from messages,
 *  so the card shows a name rather than an MRI even when the profile call fails. */
export function profileFields(mri: string, row: unknown, directory: TeamsDirectory): Record<string, unknown> {
  const name = str(row, 'displayName') ?? directory.name(mri);
  if (name) directory.remember(mri, name);
  const upn = str(row, 'userPrincipalName') ?? str(row, 'email');
  const title = str(row, 'jobTitle');
  return {
    _id: mri,
    username: upn ?? mri,
    name: name ?? mri,
    roles: [],
    bio: title && title !== '' ? title : null,
    bot: mri.startsWith('28:'),
  };
}

/** The `threadProperties.topic` of a chat-service conversation, when set. The
 *  live shape (probed 2026-10-22) carries a real topic but no description or
 *  member count there, so those are left for the members list. */
export function conversationTopic(doc: unknown): string | null {
  const props = (doc as { threadProperties?: unknown } | null | undefined)?.threadProperties;
  const value = str(props, 'topic');
  return value && value.trim() !== '' ? value : null;
}

/** Substrate search hits for one room as messages. Keeps only hits whose
 *  conversation is `rid`. Substrate indexes Teams messages from Exchange, so a
 *  hit has no chat-service message id (the id is synthetic, prefixed so it never
 *  collides with a real one) and names the author without an MRI (resolved from
 *  the directory when known). */
export function searchHits(body: unknown, rid: string, directory: TeamsDirectory): LocalMessage[] {
  const sets = (body as { EntitySets?: unknown } | null | undefined)?.EntitySets;
  const first = Array.isArray(sets) ? (sets[0] as { ResultSets?: unknown } | undefined) : undefined;
  const resultSets = Array.isArray(first?.ResultSets) ? (first.ResultSets[0] as { Results?: unknown } | undefined) : undefined;
  const results = resultSets?.Results;
  if (!Array.isArray(results)) return [];
  const out: LocalMessage[] = [];
  for (const hit of results) {
    const source = (hit as { Source?: unknown } | null | undefined)?.Source;
    if (!source) continue;
    if (str(source, 'ClientConversationId') !== rid && str(source, 'ClientThreadId') !== rid) continue;
    const sent = str(source, 'DateTimeSent');
    const ts = sent ? Date.parse(sent) : NaN;
    if (!Number.isFinite(ts)) continue;
    const email = (source as { From?: { EmailAddress?: unknown } }).From?.EmailAddress;
    const name = str(email, 'Name');
    const item = str(source, 'ImmutableId') ?? str(source, 'ItemId') ?? str(source, 'Id') ?? 'hit';
    out.push({
      id: `${rid}/search:${item}`,
      rid,
      text: str(source, 'Preview'),
      ts,
      authorId: (name && directory.mriFor(name)) || '',
      authorName: name,
      systemType: null,
      threadId: null,
      threadCount: 0,
      threadLast: null,
      threadShown: false,
      editedAt: null,
      md: null,
      attachments: null,
      reactions: null,
      urls: null,
      callId: null,
      encryptedRaw: null,
      pinned: false,
      starred: null,
      updatedAt: ts,
    });
  }
  return out;
}

/** A threads-service roster as a member page: each row is `{id: <mri>, role}`,
 *  the name resolved from the directory, optionally filtered by display name.
 *  Read-only: Teams gives no add/remove/role-change route here. */
export function rosterPage(body: unknown, directory: TeamsDirectory, filter: string): MemberPage {
  const rows = (body as { members?: unknown } | null | undefined)?.members;
  const needle = filter.trim().toLowerCase();
  const members: RoomMember[] = [];
  if (Array.isArray(rows)) {
    for (const m of rows) {
      const mri = str(m, 'id');
      if (!mri) continue;
      const name = directory.name(mri);
      const username = directory.shown(mri);
      if (needle && !username.toLowerCase().includes(needle) && !(name ?? '').toLowerCase().includes(needle)) continue;
      const role = str(m, 'role');
      members.push({ id: mri, username, name, status: null, avatarEtag: null, roles: role ? [role] : [] });
    }
  }
  return { members, total: members.length };
}

const PREVIEWED_KINDS = new Set(['Text', 'RichText/Html', 'RichText']);

function preview(last: unknown, directory: TeamsDirectory): { text: string; author: string | null; at: number } | null {
  const kind = str(last, 'messageType') ?? '';
  if (kind !== 'Text' && kind !== 'RichText/Html' && kind !== 'RichText') return null;
  const from = str(last, 'from');
  const name = str(last, 'imDisplayName');
  if (from && name) directory.remember(mriOf(from), name);
  const at = instant(last, 'composeTime') ?? int(last, 'id');
  if (at === null) return null;
  const shown = body({ content: (last as Doc).content, messagetype: kind, subject: subject(last) });
  const text = shown.text !== '' ? shown.text : shown.quotes.find((quote) => quote.room !== undefined)?.text ?? '';
  return { text, author: from ? directory.shown(mriOf(from)) : null, at };
}

function lastAt(entry: unknown): number | null {
  const last = (entry as Doc)?.lastMessage;
  return last ? (instant(last, 'composeTime') ?? int(last, 'id')) : null;
}

/** The server id of the last message the aggregator carries for a chat or channel. */
export function lastId(entry: unknown): number | null {
  return int((entry as Doc)?.lastMessage, 'id');
}

/** The time of the last message that makes a room unread: membership, topic
 *  and control events are never stored, so they cannot be read past. */
function unreadAt(entry: unknown): number | null {
  const last = (entry as Doc)?.lastMessage;
  if (!last) return null;
  const kind = str(last, 'messageType') ?? '';
  if (neverShown(kind)) return null;
  return instant(last, 'composeTime') ?? int(last, 'id');
}

/** The entry read up to message `id`, as a mark read leaves it. */
export function readUpTo(entry: Doc, id: number): Doc {
  const seen = horizon(entry);
  const { [MARKED_UNREAD]: marked, ...unmarked } = entry;
  if (seen !== null && seen >= id) return marked === undefined ? entry : unmarked;
  const out: Doc = { ...unmarked, consumptionHorizon: { originalArrivalTime: id, timeStamp: Date.now() } };
  if ('isRead' in entry) out.isRead = true;
  if ('isMessageRead' in entry) out.isMessageRead = true;
  return out;
}

/** A chat the chat service lists (`users/ME/conversations`) in the
 *  aggregator's chat shape, for one the snapshot left out: its topic, kind,
 *  last message and read horizon, and for a one-to-one chat
 *  (`19:<a>_<b>@unq.gbl.spaces`) its two members; my chat with myself
 *  (`SELF_CHAT`) with none. Null for a channel (its team's snapshot files it),
 *  another `48:` system conversation (call logs, activity) or one with no
 *  message yet. Mirrors `listed_chat` in `rv-teams`. */
export function listedChat(conversation: unknown): Doc | null {
  const id = str(conversation, 'id');
  const props = (conversation as Doc | null | undefined)?.threadProperties;
  const kind = str(props, 'threadType') ?? '';
  if (!id || !(id.startsWith('19:') || id === SELF_CHAT) || id.endsWith('@thread.tacv2') || id.endsWith('@thread.skype') || kind === 'space' || kind === 'topic') return null;
  const last = (conversation as Doc).lastMessage as Doc | undefined;
  const meeting = kind === 'meeting' || id.startsWith('19:meeting_');
  if ((!last || int(last, 'id') === null) && !meeting) return null;
  const pair = id.endsWith('@unq.gbl.spaces') ? id.slice(3, -'@unq.gbl.spaces'.length) : null;
  const members = pair === null ? [] : pair.split('_').filter((oid) => oid !== '').map((oid) => ({ mri: `8:orgid:${oid}` }));
  return applyState({
    id,
    chatType: meeting ? 'meeting' : 'chat',
    isOneOnOne: pair !== null,
    members,
    lastMessage: last && {
      messageType: last.messagetype, content: last.content, from: last.from, imDisplayName: last.imdisplayname,
      composeTime: last.composetime ?? last.originalarrivaltime, id: last.id,
    },
  }, conversation as Doc);
}

/** The entry's mark that I marked the chat unread in Teams. */
const MARKED_UNREAD = 'markedUnread';
export const HIDE_TIMES = ['hiddenTime', 'unpinnedTime', 'historyHiddenTime'];
const READ_FLAGS = ['isRead', 'isMessageRead', 'isLastMessageFromMe'];

/** An instant Teams writes as a date or in milliseconds. */
function moment(v: unknown, key: string): number | null {
  const at = int(v, key) ?? instant(v, key);
  return at !== null && at > 0 ? at : null;
}

/** What the chat service's copy of a conversation (listed, read or pushed)
 *  says of a chat beside its messages, into its entry: its topic, its members,
 *  how far I read it, whether I marked it unread, when I hid it. Only what the
 *  copy names is touched. Mirrors `apply_state`. */
export function applyState(entry: Doc, conversation: Doc): Doc {
  const out: Doc = { ...entry };
  const topic = (conversation.threadProperties as Doc | undefined)?.topic;
  if (typeof topic === 'string') {
    const title = decodeEntities(topic);
    if (title === '') delete out.title;
    else out.title = title;
  }
  const members = (Array.isArray(conversation.members) ? (conversation.members as Doc[]) : [])
    .map((m) => str(m, 'id') ?? str(m, 'mri'))
    .filter((mri): mri is string => mri !== null && /^(8|28):/.test(mri));
  if (members.length > 0) out.members = members.map((mri) => ({ mri }));
  const props = conversation.properties;
  const first = (key: string) => str(props, key)?.split(';')[0];
  advanceHorizon(out, Number(first('consumptionhorizon') ?? 0));
  const mark = first('consumptionHorizonBookmark');
  if (mark !== undefined) {
    if (Number(mark) > 0) out[MARKED_UNREAD] = true;
    else delete out[MARKED_UNREAD];
  }
  const at = moment(props, 'historyHiddenTime');
  if (at !== null) out.historyHiddenTime = at;
  return out;
}

/** A read horizon only moves forward, and then speaks for the read flags. */
function advanceHorizon(entry: Doc, seen: number): void {
  const before = horizon(entry);
  if (!(seen > 0) || (before !== null && before >= seen)) return;
  entry.consumptionHorizon = { originalArrivalTime: seen };
  for (const key of READ_FLAGS) delete entry[key];
}

export function markedUnread(entry: unknown): boolean {
  return (entry as Doc | null | undefined)?.[MARKED_UNREAD] === true;
}

/** Whether the chat was marked unread in Teams, or read less far than `id`
 *  since: a read already sent must then be sent again. */
export function unreadAgain(entry: unknown, id: number): boolean {
  const seen = horizon(entry);
  return markedUnread(entry) || (seen !== null && seen < id);
}

/** A group nobody named whose people are not known: it has no name to show. */
export function nameless(chat: unknown): boolean {
  const members = (chat as Doc).members;
  return /^19:(?!meeting_)[\w=-]+@thread\.v2$/.test(str(chat, 'id') ?? '') && str(chat, 'title') === null
    && !(Array.isArray(members) && members.length > 0);
}

/** An aggregator chat as a room. */
/** A person a people search found. */
export type TeamsPerson = { mri: string; name: string; upn: string | null };

/** The people suggestions request for `query`, as Teams' web app words it.
 *  Mirrors `people_request` in `rv-teams`. */
export function peopleRequest(query: string, cvid: string): Doc {
  const any = (field: string, values: string[]) => ({ Or: values.map((v) => ({ Term: { [field]: v } })) });
  return {
    EntityRequests: [{
      Query: { QueryString: query, DisplayQueryString: query },
      EntityType: 'People',
      Size: 20,
      Fields: ['Id', 'MRI', 'DisplayName', 'EmailAddresses', 'PeopleType', 'PeopleSubtype', 'UserPrincipalName', 'JobTitle', 'ExternalDirectoryObjectId'],
      Filter: { And: [
        any('PeopleType', ['Person', 'Other']),
        any('PeopleSubtype', ['OrganizationUser', 'MTOUser', 'Guest']),
        any('Flags', ['NonHidden']),
      ] },
      Provenances: ['Mailbox', 'Directory'],
      From: 0,
      ServeNoEmailContacts: true,
    }, {
      Query: { QueryString: query },
      EntityType: 'Chat',
      Size: 20,
    }],
    Scenario: { Name: 'peoplepicker.newChat' },
    Cvid: cvid,
    AppName: 'Microsoft Teams',
    LogicalId: cvid,
  };
}

/** The people of a suggestions body (`Groups[].Suggestions[]` of type People), me left out. */
export function people(body: unknown, me: string): TeamsPerson[] {
  const groups = Array.isArray((body as Doc | null)?.Groups) ? ((body as Doc).Groups as Doc[]) : [];
  const out: TeamsPerson[] = [];
  for (const group of groups) {
    const type = str(group, 'Type');
    if (type !== null && type !== 'People') continue;
    for (const row of Array.isArray(group.Suggestions) ? (group.Suggestions as Doc[]) : []) {
      const subtype = str(row, 'PeopleSubtype');
      if (subtype === 'PublicDistributionList' || subtype === 'UnifiedGroup') continue;
      const oid = str(row, 'ExternalDirectoryObjectId');
      const raw = str(row, 'MRI') ?? (oid ? `8:orgid:${oid}` : null);
      const mri = raw?.startsWith('8:orgid:') ? `8:orgid:${raw.slice(8).toLowerCase()}` : raw;
      if (!mri || mri === me) continue;
      out.push({ mri, name: str(row, 'DisplayName') ?? mri, upn: str(row, 'UserPrincipalName') });
    }
  }
  return out;
}

/** Whether `held`'s last message is newer than `listed`'s for the same room:
 *  the aggregator's snapshot trails live pushes, and must not rewind a
 *  preview. By message id (Teams' arrival ms), then compose time. Mirrors
 *  `newer_last`. */
export function newerLast(held: Doc, listed: Doc): boolean {
  const a = held.lastMessage as Doc | undefined, b = listed.lastMessage as Doc | undefined;
  if (!b) return a !== null && typeof a === 'object';
  if (!a) return false;
  const id = (m: Doc) => { const v = Number(m.id); return Number.isFinite(v) && m.id !== undefined && m.id !== null ? v : null; };
  const ia = id(a), ib = id(b);
  if (ia !== null && ib !== null) return ia > ib;
  const ta = Date.parse(String(a.composeTime ?? '')), tb = Date.parse(String(b.composeTime ?? ''));
  return Number.isFinite(ta) && Number.isFinite(tb) && ta > tb;
}

/** `listed` keeping `held`'s newer last message and read state. Mirrors `keep_newer_last`. */
export function keepNewerLast(held: Doc, listed: Doc): Doc {
  if (!newerLast(held, listed)) return listed;
  const out: Doc = { ...listed };
  for (const key of ['lastMessage', 'isRead', 'isMessageRead', 'isLastMessageFromMe']) {
    if (key in held) out[key] = held[key];
  }
  return out;
}

/** The snapshot's `entry` for a chat, caught up with the chat service's
 *  `listed` copy (`listedChat`): its newer last message and later read
 *  horizon; the snapshot's read flags are dropped once either moved, the read
 *  state then following the horizon. Mirrors `catch_up_listed`. */
export function catchUpListed(entry: Doc, listed: Doc): Doc {
  const out: Doc = { ...entry };
  if (newerLast(listed, entry) && listed.lastMessage) {
    out.lastMessage = listed.lastMessage;
    for (const key of READ_FLAGS) delete out[key];
  }
  advanceHorizon(out, horizon(listed) ?? 0);
  if (markedUnread(listed)) out[MARKED_UNREAD] = true;
  if (listed.historyHiddenTime !== undefined) out.historyHiddenTime = listed.historyHiddenTime;
  if (listed.members !== undefined && !(Array.isArray(out.members) && out.members.length > 0)) out.members = listed.members;
  return out;
}

/** The one-to-one chat of two people by their `8:orgid:` MRIs: Teams names
 *  it after their two directory ids in ascending order. Mirrors `one_on_one_id`. */
export function oneOnOneId(me: string, other: string): string | null {
  const oid = (mri: string) => {
    // Teams names it in lower case; an id a search spelled in upper case named another chat.
    const rest = mri.startsWith('8:orgid:') ? mri.slice(8).toLowerCase() : '';
    return rest !== '' && !rest.includes('_') ? rest : null;
  };
  const a = oid(me), b = oid(other);
  if (a === null || b === null || a === b) return null;
  return a < b ? `19:${a}_${b}@unq.gbl.spaces` : `19:${b}_${a}@unq.gbl.spaces`;
}

/** The two members a one-to-one chat id names, as MRIs. */
export function oneOnOneMembers(rid: string): string[] | null {
  const m = /^19:([^_@]+)_([^_@]+)@unq\.gbl\.spaces$/.exec(rid);
  return m && [`8:orgid:${m[1]}`, `8:orgid:${m[2]}`];
}

/** The chat service's request creating a one-to-one chat from its id: Teams
 *  answers 404 to a first message posted before the chat exists. */
export function oneOnOneThread(rid: string): Doc | null {
  const members = oneOnOneMembers(rid);
  if (members === null) return null;
  return {
    members: members.map((id) => ({ id, role: 'Admin' })),
    properties: { threadType: 'chat', fixedRoster: 'true', uniquerosterthread: 'true' },
  };
}

/** A one-to-one chat with no message yet, as an aggregator entry: created on
 *  Teams' side when its first message is sent. */
export function newOneOnOne(me: string, other: string, now: number): Doc | null {
  const id = oneOnOneId(me, other);
  if (id === null) return null;
  return { id, chatType: 'chat', isOneOnOne: true, isRead: true, members: [{ mri: me }, { mri: other }], createdAt: new Date(now).toISOString() };
}

/** The chat service's request creating a group chat of me and these people,
 *  as Teams' web app sends it: every member an admin, no topic. */
export function groupThread(me: string, others: readonly string[]): Doc {
  return { members: [me, ...others].map((id) => ({ id, role: 'Admin' })), properties: { threadType: 'chat' } };
}

const groupId = /^19:(?!meeting_)[a-zA-Z0-9_=-]+@thread\.v2$/;

export function groupMembers(ids: readonly (string | null)[]): string | null {
  const sorted = ids.map(id => id?.toLowerCase() ?? '').sort();
  if (sorted.length < 3 || sorted.some((id, i) => !id.startsWith('8:') || id === sorted[i - 1])) return null;
  return JSON.stringify(sorted);
}

export function suggestedGroups(body: Doc, me: string): Map<string, string> {
  const matches = new Map<string, string>();
  for (const group of Array.isArray(body.Groups) ? body.Groups : []) {
    if (group?.Type !== 'Chat' || !Array.isArray(group.Suggestions)) continue;
    for (const row of group.Suggestions) {
      const id = str(row, 'ThreadId');
      if (!id || !groupId.test(id) || row.ThreadType !== 'Chat' || str(row, 'Name') || !Array.isArray(row.ChatMembers)) continue;
      const members = row.ChatMembers.map((m: unknown) => str(m, 'MRI'));
      if (!members.some((id: string | null) => id?.toLowerCase() === me.toLowerCase())) members.push(me);
      if (int(row, 'TotalChatMembersCount') !== members.length) continue;
      const key = groupMembers(members);
      if (key && !matches.has(key)) matches.set(key, id);
    }
  }
  return matches;
}

export function sameGroup(chat: Doc, wanted: string): boolean {
  return groupId.test(str(chat, 'id') ?? '') && chat.chatType === 'chat' && !str(chat, 'title') && chat.isOneOnOne !== true
    && Array.isArray(chat.members) && groupMembers(chat.members.map(m => str(m, 'mri'))) === wanted;
}

export function rosterMatches(roster: Doc, rid: string, wanted: string): boolean {
  const props = roster.properties ?? roster.threadProperties;
  return (str(roster, 'id') ?? rid) === rid && (str(props, 'threadType') ?? 'chat').toLowerCase() === 'chat' && !str(props, 'topic')
    && Array.isArray(roster.members) && groupMembers(roster.members.map(m => str(m, 'id'))) === wanted;
}

export function createdGroupId(body: unknown, location?: string): string | null {
  for (const id of [str((body as Doc | null)?.threadResource, 'id'), str(body, 'id'), str(body, 'threadId')]) {
    if (id && groupId.test(id)) return id;
  }
  const path = location?.split(/[?#]/, 1)[0];
  const segment = path?.match(/\/threads\/([^/]+)\/*$/)?.[1];
  if (!segment) return null;
  try {
    const rid = decodeURIComponent(segment);
    return groupId.test(rid) ? rid : null;
  } catch {
    return null;
  }
}

/** A group chat just created, as an aggregator entry, listed until Teams lists it. */
export function newGroupChat(id: string, me: string, others: readonly string[], now: number): Doc {
  return { id, chatType: 'chat', isOneOnOne: false, isRead: true, members: [me, ...others].map((mri) => ({ mri })), createdAt: new Date(now).toISOString() };
}

/** A chat of several people: neither a one-to-one nor a meeting's chat. */
export function isGroupChat(entry: unknown): boolean {
  const id = str(entry, 'id');
  return id !== null && id.endsWith('@thread.v2') && (entry as Doc).isOneOnOne !== true && str(entry, 'chatType') !== 'meeting';
}

/** A bot or app member (`28:`): Teams leaves it out of a chat's name. */
export function isBot(mri: string): boolean {
  return mri.startsWith('28:');
}

/** A chat named after its members: the people I talk with, not the bots
 *  added to it, and none whose name is unknown while one is known. */
export function chatRoom(me: string, chat: unknown, directory: TeamsDirectory): LocalRoom | null {
  const rid = str(chat, 'id');
  if (!rid) return null;
  const listed = (Array.isArray((chat as Doc).members) ? ((chat as Doc).members as Doc[]) : [])
    .map((m) => str(m, 'mri')).filter((m): m is string => m !== null && m !== me && !isBot(m));
  const members = rid === SELF_CHAT ? [me] : listed;
  const meeting = str(chat, 'chatType') === 'meeting';
  const oneOnOne = (chat as Doc).isOneOnOne === true || (!meeting && members.length === 1 && str(chat, 'title') === null);
  const last = preview((chat as Doc).lastMessage, directory);
  const named = members.map((m) => directory.name(m)).filter((n): n is string => n !== null);
  const others = named.length > 0 ? named : members.map((m) => directory.shown(m));
  const display = str(chat, 'title') ?? (others.length > 0 ? others.join(', ') : null);
  const at = last?.at ?? lastAt(chat);
  return {
    rid,
    type: meeting ? 'p' : 'd',
    name: display ?? rid,
    displayName: display,
    encrypted: false,
    readOnly: false,
    dmOtherUid: oneOnOne ? (members[0] ?? null) : null,
    dmOtherUsername: null,
    lastMessage: last?.text ?? null,
    lastMessageType: null,
    lastMessageTs: at,
    keepPreview: last === null,
    avatarEtag: null,
    updatedAt: at ?? instant(chat, 'createdAt') ?? 0,
  };
}

/** A channel's own name, "General" for a team's default one. */
export function channelName(channel: unknown): string {
  return str(channel, 'displayName') ?? 'General';
}

/** How a channel shows outside its team's section, where every team's
 *  default channel would otherwise read "General". */
export function qualifiedName(team: string, channel: string): string {
  const named = team !== '' && channel.slice(0, team.length).toLowerCase() === team.toLowerCase()
    && !/^[\p{L}\p{N}]/u.test(channel.slice(team.length));
  return named ? channel : `${team} · ${channel}`;
}

/** An aggregator channel as a room, named after its team too: the team's own
 *  section shows the channel's name alone. */
export function channelRoom(channel: unknown, team: string | null, directory: TeamsDirectory): LocalRoom | null {
  const rid = str(channel, 'id');
  if (!rid) return null;
  const name = channelName(channel);
  const last = preview((channel as Doc).lastMessage, directory);
  const at = last?.at ?? lastAt(channel);
  const standard = (str(channel, 'channelType') ?? 'Standard') === 'Standard';
  return {
    rid,
    type: standard ? 'c' : 'p',
    name,
    displayName: team === null ? name : qualifiedName(team, name),
    encrypted: false,
    readOnly: false,
    dmOtherUid: null,
    dmOtherUsername: null,
    lastMessage: last?.text ?? null,
    lastMessageType: null,
    lastMessageTs: at,
    keepPreview: last === null,
    avatarEtag: null,
    updatedAt: at ?? 0,
  };
}

export function horizon(entry: unknown): number | null {
  const value = int((entry as Doc)?.consumptionHorizon, 'originalArrivalTime');
  return value && value > 0 ? value : null;
}

/** A chat's or channel's read state. Teams gives no count: an unread room
 *  counts one. A channel with no read horizon is one never opened or hidden,
 *  which Teams shows as read; a chat Teams marks hidden is listed again once
 *  its last message is one it shows. A channel's `isFavorite` is Teams' older "shown
 *  in the team list" (every team's General carries it): a pinned one is the
 *  favorite. */
export function toSubscription(rid: string, entry: unknown, me: string, team: { id: string; name: string } | null): LocalSubscription {
  const doc = entry as Doc;
  const flag = typeof doc.isRead === 'boolean' ? doc.isRead : typeof doc.isMessageRead === 'boolean' ? doc.isMessageRead : null;
  const from = str(doc.lastMessage, 'from');
  const mine = doc.isLastMessageFromMe === true || (from !== null && mriOf(from) === me);
  const last = unreadAt(entry), seen = horizon(entry);
  const newer = last !== null && (seen === null ? team === null : last > seen);
  const hiddenChannel = team !== null && doc.isFavorite === false;
  const flagged = (read: boolean) => !read && (team === null || last !== null);
  const unread = !hiddenChannel && (markedUnread(entry) || (!mine && (flag === null ? newer : flagged(flag))));
  const spoken = PREVIEWED_KINDS.has(str(doc.lastMessage, 'messageType') ?? '');
  const hiddenAt = Math.max(0, ...HIDE_TIMES.map((key) => moment(doc, key) ?? 0));
  const spokenSince = spoken && (hiddenAt === 0 || (lastAt(entry) ?? 0) > hiddenAt);
  const putAway = doc.hidden === true || moment(doc, 'historyHiddenTime') !== null;
  const hidden = (putAway && !spokenSince) || doc.isConversationDeleted === true;
  return {
    rid,
    subId: rid,
    unread: unread ? 1 : 0,
    mentions: 0,
    groupMentions: 0,
    alert: unread,
    open: !hidden,
    favorite: team === null ? doc.isFavorite === true : doc.isPinned === true,
    lastSeen: seen,
    roles: null,
    groupId: team?.id ?? null,
    groupName: team?.name ?? null,
    groupRank: null,
    e2eKey: null,
    e2eKeyId: null,
    updatedAt: Date.now(),
  };
}

/** The `{user_id, root_position}` marks of a `consumptionhorizons` body; the
 *  first field of `consumptionhorizon` is the last read message's arrival time. */
export function readPositions(body: unknown): { user_id: string; root_position: string }[] {
  const rows = (body as Doc | null)?.consumptionhorizons;
  if (!Array.isArray(rows)) return [];
  return (rows as Doc[]).flatMap((h) => {
    const id = str(h, 'id');
    const at = (str(h, 'consumptionhorizon') ?? '').split(';')[0] ?? '';
    return id && /^[1-9]\d*$/.test(at) ? [{ user_id: id, root_position: at }] : [];
  });
}
