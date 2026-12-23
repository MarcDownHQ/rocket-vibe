/**
 * Teams outbox and message actions. Teams mints the message id: the
 * optimistic row leaves with a client id derived from its own, which Teams
 * echoes on the message (`clientmessageid`), and that echo from me is what
 * proves a delivery, like the id Teams answers a send with. Teams never
 * deduplicates that client id: posted twice, it is two messages. A lost
 * answer, a replay of a row that may have gone out, or a retry looks for it
 * before ever sending again; a full window proves nothing.
 * Mirrors `pass_teams` in `apps/desktop/crates/rv-core/src/outbox.rs` and
 * `apps/desktop/crates/rv-core/src/teams/actions.rs`.
 */

import type { LocalMessage } from '@rocket-vibe/provider-api/rows';
import type { OutboxRow, OutboxStore } from '@rocket-vibe/provider-api/outbox';
import type { Ingest, Outbox } from '@rocket-vibe/provider-api/provider';
import { TeamsError } from './auth.ts';
import type { TeamsClient } from './client.ts';
import { firstLink, linkEntry, youtubeEntry, youtubeId, youtubeVideo } from './linkPreviews.ts';
import { endpointId } from './trouter.ts';
import { Later } from './later.ts';
import { retainedImages, subject, TeamsDirectory, int, learnMentioned, outgoingPost, mentionToken, markedUnread, mriOf, oneOnOneThread, unreadAgain, reactionKey, replyHtml, replyQuote, replyTarget, splitId, str, withoutSubject } from './translate.ts';

type Doc = Record<string, unknown>;

function cardSpan(id: string): string {
  return `<span class="inline-compose-card" itemid="${id}" itemscope="" itemtype="http://schema.skype.com/InputExtension"><span itemprop="cardId" content="${id}"></span></span>`;
}

function rows(value: unknown): Doc[] {
  try {
    const items: unknown = typeof value === 'string' ? JSON.parse(value) : value;
    return Array.isArray(items) ? items.filter((v): v is Doc => !!v && typeof v === 'object') : [];
  } catch { return []; }
}

export function editPayload(current: Doc, body: ReturnType<typeof composeMessage>, replies: string): Doc {
  const old = (current.properties ?? {}) as Doc;
  const properties: Doc = { ...body.properties, edittime: String(Date.now()) };
  for (const key of ['files', 'qtdMsgs', 'importance']) if (old[key] !== undefined) properties[key] = old[key];
  const title = subject(current);
  if (properties.subject === undefined && title !== null) properties.subject = escape(title);
  const urls = new Set(Array.from(body.content.matchAll(/<a href="([^"]+)"/g), m => m[1]));
  const links = rows(old.links).filter(row => typeof row.url === 'string' && urls.has(escape(row.url)));
  if (links.length) properties.links = JSON.stringify(links);
  let content = replies + body.content + retainedImages(current).map(src => `<img src="${escape(src)}">`).join('');
  const cards = rows(old.cards).filter(card => {
    const id = str(card, 'cardClientId');
    if (!id) return true;
    if (id.startsWith('app-preview-card-') && !links.some(link=>link.previewenabled===false)) return false;
    if (/^[A-Za-z0-9_-]{1,150}$/.test(id)) content += cardSpan(id);
    return true;
  });
  if (cards.length) properties.cards = JSON.stringify(cards);
  return { id: current.id, amsreferences: current.amsreferences, content, properties, messagetype: 'RichText/Html', contenttype: 'text' };
}

const UNKNOWN = Symbol('delivery unknown');
const AMBIGUOUS = Symbol('delivery ambiguous');
const DELIVERY_UNCERTAIN = 'Delivery could not be confirmed. Check the conversation before retrying.';
const CHECK_DEPTH = 200;
const CLOCK_SKEW_MS = 120_000;
const VIEW = 'view=msnp24Equivalent%7CsupportsMessageProperties';
const PREVIEW_WITHIN_MS = 4_000;

const escape = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

/** Typed markdown as the HTML Teams' own composer stores and renders: code
 *  blocks, headings, lists, quotes, tables, then bold, italic, strikethrough,
 *  inline code and links inside each line; anything else stays text. A blank
 *  line between two paragraphs is a `&nbsp;` one, an empty `<p>` having no
 *  height in Teams; around the other blocks it only separates. */
export function toHtml(text: string): string {
  const lines = text.split('\n');
  const nextShown = (from: number) => {
    while (from < lines.length && lines[from]!.trim() === '') from++;
    return from;
  };
  let out = '';
  let afterParagraph = false;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!;
    const trimmed = line.trimStart();
    if (trimmed === '') {
      const next = nextShown(i);
      if (afterParagraph && next < lines.length && !startsBlock(lines, next)) out += '<p>&nbsp;</p>';
      continue;
    }
    afterParagraph = false;
    if (trimmed.startsWith('```')) {
      const code: string[] = [];
      for (i++; i < lines.length && !lines[i]!.trimStart().startsWith('```'); i++) code.push(escape(lines[i]!));
      out += `<pre><code>${code.join('\n')}</code></pre>`;
      continue;
    }
    const heading = HEADING.exec(trimmed);
    if (heading) {
      const level = heading[1]!.length;
      out += `<h${level}>${inline(heading[2]!)}</h${level}>`;
      continue;
    }
    const quote = quoted(trimmed);
    if (quote !== null) {
      const parts = [inline(quote)];
      while (i + 1 < lines.length && quoted(lines[i + 1]!.trimStart()) !== null) parts.push(inline(quoted(lines[++i]!.trimStart())!));
      out += `<blockquote><p>${parts.join('<br>')}</p></blockquote>`;
      continue;
    }
    const item = listItem(trimmed);
    if (item) {
      const items = [inline(item.text)];
      for (;;) {
        const at = nextShown(i + 1);
        const next = listItem(lines[at]?.trimStart() ?? '');
        if (!next || next.ordered !== item.ordered) break;
        items.push(inline(next.text));
        i = at;
      }
      const tag = item.ordered ? 'ol' : 'ul';
      out += `<${tag}>${items.map((x) => `<li>${x}</li>`).join('')}</${tag}>`;
      continue;
    }
    const header = tableHeader(lines, i);
    if (header) {
      const rows = [header];
      i++;
      for (let row = tableCells(lines[i + 1] ?? ''); row; row = tableCells(lines[i + 1] ?? '')) {
        rows.push(row);
        i++;
      }
      const cells = (row: string[]) => header.map((_, at) => `<td><p>${inline(row[at] ?? '')}</p></td>`).join('');
      out += `<table itemprop="copy-paste-table"><tbody>${rows.map((row) => `<tr>${cells(row)}</tr>`).join('')}</tbody></table>`;
      continue;
    }
    out += `<p>${inline(line)}</p>`;
    afterParagraph = true;
  }
  return out || '<p></p>';
}

const HEADING = /^(#{1,6}) (.*)$/;

const quoted = (line: string): string | null => (line.startsWith('> ') ? line.slice(2) : line === '>' ? '' : null);

function startsBlock(lines: string[], at: number): boolean {
  const line = lines[at]!.trimStart();
  return line.startsWith('```') || HEADING.test(line) || quoted(line) !== null || listItem(line) !== null || tableHeader(lines, at) !== null;
}

/** The header cells of a GFM pipe table starting at `lines[at]`: its next line
 *  is the `| --- |` one, with as many cells. */
function tableHeader(lines: string[], at: number): string[] | null {
  const header = tableCells(lines[at]!);
  const rule = tableCells(lines[at + 1] ?? '');
  return header && rule && header.length === rule.length && rule.every((cell) => /^:?-+:?$/.test(cell)) ? header : null;
}

/** A line's cells between its pipes, `\|` being a typed pipe; null without one. */
function tableCells(line: string): string[] | null {
  const cells = line.trim().split(/(?<!\\)\|/);
  if (cells.length < 2) return null;
  if (cells[0] === '') cells.shift();
  if (cells.length > 1 && cells.at(-1) === '') cells.pop();
  return cells.map((cell) => cell.replaceAll('\\|', '|').trim());
}

function listItem(line: string): { ordered: boolean; text: string } | null {
  if (line.startsWith('- ') || line.startsWith('* ')) return { ordered: false, text: line.slice(2) };
  const m = /^(\d+)\. (.*)$/.exec(line);
  return m ? { ordered: true, text: m[2]! } : null;
}

/** One line's inline marks: `code` first (kept verbatim), then links, then
 *  bold, italic and strikethrough on the escaped text. */
/** The word a mention of everyone in a group chat is typed as, and the name it is sent with. */
export const EVERYONE = 'Everyone';

export function composeMessage(text: string, directory: TeamsDirectory, title?: string, everyone: string | null = null) {
  const people = new Map<string, {mri: string; name: string} | null>();
  if (text.includes('@')) {
    for (const [mri, name] of directory.displayNames()) {
      if (!mri.startsWith('8:orgid:')) continue;
      for (const key of [escape(name), mentionToken(mri)]) {
        if (!key) continue;
        people.set(key, people.has(key) && people.get(key)?.mri !== mri ? null : { mri, name });
      }
    }
  }
  const keys = [...people.keys()].sort((a,b) => b.length - a.length);
  const schema = 'http://schema.skype.com/Mention';
  const mentions: Doc[] = [];
  let skip = false;
  const content = toHtml(text).split(/(<[^>]+>)/).map((part) => {
    if (part.startsWith('<')) {
      if (/^<(code>|a )/.test(part)) skip = true;
      if (/^<\/(code|a)>/.test(part)) skip = false;
      return part;
    }
    if (skip || !part.includes('@')) return part;
    let out = '', start = 0;
    for (let at = part.indexOf('@'); at >= 0; at = part.indexOf('@', at + 1)) {
      if (at < start || /[\p{L}\p{N}._-]$/u.test(part.slice(0, at))) continue;
      const rest = part.slice(at + 1);
      const key = keys.find(k => rest.startsWith(k) && !/^[\p{L}\p{N}_-]/u.test(rest.slice(k.length)));
      const person = key && people.get(key);
      if ((!key || !person) && everyone !== null && new RegExp(`^${EVERYONE}(?![\\p{L}\\p{N}_-])`, 'u').test(rest)) {
        const itemid = mentions.length;
        mentions.push({ '@type': schema, itemid, mri: everyone, mentionType: 'everyone', displayName: EVERYONE });
        out += part.slice(start, at) + `<span itemtype="${schema}" itemscope="" itemid="${itemid}">${EVERYONE}</span>`;
        start = at + 1 + EVERYONE.length;
        continue;
      }
      if (!key || !person) continue;
      out += part.slice(start, at) + person.name.split(/\s+/).map(displayName => {
        const itemid = mentions.length;
        mentions.push({ '@type': schema, itemid, mri: person.mri, mentionType: 'person', displayName });
        return `<span itemtype="${schema}" itemscope="" itemid="${itemid}">${escape(displayName)}</span>`;
      }).join('&nbsp;');
      start = at + 1 + key.length;
    }
    return out + part.slice(start);
  }).join('');
  const properties = {
    ...(mentions.length ? { mentions: JSON.stringify(mentions) } : {}),
    ...(title !== undefined ? { subject: escape(title) } : {}),
  };
  return { content, ...(Object.keys(properties).length ? { properties } : {}) };
}

function inline(line: string): string {
  const parts = line.split('`');
  const ticks = parts.length - 1;
  return parts.map((part, i) => (i % 2 === 1 ? (ticks >= i + 1 ? `<code>${escape(part)}</code>` : '`' + marks(part)) : marks(part))).join('');
}

function marks(text: string): string {
  let out = '';
  let rest = text;
  for (;;) {
    const m = /\[([^\]]*)\]\((https?:\/\/[^)\s]+)\)/.exec(rest);
    if (!m) break;
    out += prose(rest.slice(0, m.index)) + `<a href="${escape(m[2]!)}">${emphasis(escape(m[1]!))}</a>`;
    rest = rest.slice(m.index + m[0].length);
  }
  return out + prose(rest);
}

function prose(text: string): string {
  let out = '';
  let start = 0;
  for (const match of text.matchAll(/https?:\/\/[^\s<>"]+/gi)) {
    if (wordChar(text[match.index - 1]) || text[match.index - 1] === '_') continue;
    let href = match[0].replace(/[.,;:!?'’»]+$/, '');
    for (const [open, close] of [['(', ')'], ['[', ']'], ['{', '}']] as const) {
      let excess = href.split(close).length - href.split(open).length;
      while (excess-- > 0 && href.endsWith(close)) href = href.slice(0, -1);
    }
    try {
      if (!new URL(href).hostname) continue;
    } catch {
      continue;
    }
    const escaped = escape(href);
    out += emphasis(escape(text.slice(start, match.index))) + '<a href="' + escaped + '">' + escaped + '</a>';
    start = match.index + href.length;
  }
  return out + emphasis(escape(text.slice(start)));
}

function emphasis(text: string): string {
  return wrap(wrap(wrap(wrap(wrap(text, '**', 'b'), '~~', 's'), '__', 'b'), '*', 'i'), '_', 'i');
}

const wordChar = (c: string | undefined) => c !== undefined && /[\p{L}\p{N}]/u.test(c);

function findMark(text: string, mark: string, opening: boolean, from = 0): number {
  for (let at = text.indexOf(mark, from); at >= 0; at = text.indexOf(mark, at + mark.length)) {
    const before = text[at - 1], after = text[at + mark.length];
    const underscore = mark.startsWith('_');
    const intraword = underscore && wordChar(before) && wordChar(after);
    const doubled = mark.length === 1 && (after === mark || before === mark);
    const ok = opening ? !wordChar(before) || !underscore : !wordChar(after) || !underscore;
    if (!intraword && !doubled && ok && !(underscore && after === '@')) return at;
  }
  return -1;
}

/** Pairs of `mark` around non-blank text become `<tag>`; an unpaired mark
 *  stays as typed, and `_` inside a word (snake_case) is left alone. */
function wrap(text: string, mark: string, tag: string): string {
  let out = '';
  let rest = text;
  for (;;) {
    const open = findMark(rest, mark, true);
    if (open < 0) break;
    const start = open + mark.length;
    const close = findMark(rest, mark, false, start);
    if (close < 0) break;
    const inner = rest.slice(start, close);
    if (!inner.trim() || inner.startsWith(' ') || inner.endsWith(' ')) {
      out += rest.slice(0, start);
      rest = rest.slice(start);
      continue;
    }
    out += rest.slice(0, open) + `<${tag}>${inner}</${tag}>`;
    rest = rest.slice(close + mark.length);
  }
  return out + rest;
}

/** The client id a queued row is sent with: digits, like Teams' own, and the same on every try. */
export function clientMessageId(rowId: string): string {
  const hex = [...rowId].filter((c) => /[0-9a-f]/i.test(c)).slice(0, 15).join('');
  return hex ? BigInt(`0x${hex}`).toString() : rowId;
}

/** The conversation a message goes to: a channel reply names its root. */
export function threadTarget(rid: string, threadId: string | null): string {
  const root = threadId === null ? null : splitId(threadId);
  return root ? `${rid};messageid=${root.server}` : rid;
}

/** A lost answer, not a refusal: the message may have gone out. */
const uncertain = (e: unknown) => !(e instanceof TeamsError) || e.status === 0 || e.status >= 500;
const deferred = (e: unknown) => e instanceof TeamsError && (e.status === 429 || e.status === 401);

/** The text as Teams HTML, a reply's leading link turned into the quote Teams
 *  shows; the quoted message unreadable, the reply goes alone. */
export async function composeWithQuote(client: TeamsClient, directory: TeamsDirectory, rid: string, text: string, everyone: string | null, title?: string) {
  const target = replyTarget(rid, text);
  const body = composeMessage(target?.rest ?? text, directory, title, everyone);
  if (target !== null) {
    const original = await client.chat('GET', await client.conversation(rid, ['messages', target.server], VIEW)).then((r) => r.body as Doc, () => null);
    body.content = ((original && replyQuote(original, directory)) ?? '') + body.content;
  }
  return { ...body, content: client.expandEmojis(body.content) };
}

/** Posts a message, making first a one-to-one chat nobody wrote in yet, which
 *  Teams answers 404 for; answers the message's server id when Teams gives it. */
export async function postMessage(client: TeamsClient, rid: string, threadId: string | null, message: Doc): Promise<string | null> {
  const url = await client.conversation(threadTarget(rid, threadId), ['messages']);
  const send = async () => {
    const { body, location } = await client.chat('POST', url, message);
    const id = int(body, 'OriginalArrivalTime');
    return id !== null ? String(id) : /\/(\d+)$/.exec(location ?? '')?.[1] ?? null;
  };
  try {
    return await send();
  } catch (e) {
    const thread = threadId === null ? oneOnOneThread(rid) : null;
    if (!(e instanceof TeamsError) || e.status !== 404 || thread === null) throw e;
    // 409: the other person's first message created it meanwhile.
    try { await client.createThread(thread); } catch (created) {
      if (!(created instanceof TeamsError) || created.status !== 409) throw created;
    }
    return send();
  }
}

/** How often a message is sent again after its answer was lost and Teams shows no trace of it. */
const LOST_SENDS = 4;

export class TeamsOutbox implements Outbox {
  private readonly store: OutboxStore;
  private readonly client: TeamsClient;
  private readonly directory: TeamsDirectory;
  private readonly me: { id: string; username: string };
  private readonly generateId: () => string;
  private readonly ingest: Ingest;
  private readonly now: () => number;
  private inFlight = false;
  private rerun = false;
  private readonly attempted = new Set<string>();
  private readonly explicitRetries = new Set<string>();
  private readonly startedAt: number;
  private readonly groupChat: (rid: string) => boolean;
  private readonly previewWithin: number;
  private previews: Promise<void> = Promise.resolve();
  private readonly later: Later;
  private readonly lost = new Map<string, number>();
  /** What the last refusal asks to wait before the next pass, in seconds. */
  private asked: number | null = null;

  constructor(options: {
    store: OutboxStore; client: TeamsClient; directory: TeamsDirectory; me: { id: string; username: string }; generateId: () => string; ingest: Ingest; now?: () => number;
    groupChat?: (rid: string) => boolean; previewWithin?: number; online?: () => boolean; retryUnit?: number;
  }) {
    this.store = options.store;
    this.client = options.client;
    this.directory = options.directory;
    this.me = options.me;
    this.generateId = options.generateId;
    this.ingest = options.ingest;
    this.now = options.now ?? (() => Date.now());
    this.startedAt = this.now();
    this.groupChat = options.groupChat ?? (() => false);
    this.previewWithin = options.previewWithin ?? PREVIEW_WITHIN_MS;
    this.later = new Later(() => void this.process().catch(() => {}), options.online, options.retryUnit);
  }

  async send(rid: string, text: string, threadId: string | null = null, localAttachments: string | null = null): Promise<string> {
    const id = this.generateId();
    const optimistic: LocalMessage & { text: string } = {
      id, rid, text, ts: this.now(), authorId: this.me.id, authorName: this.me.username, systemType: null, threadId,
      threadCount: 0, threadLast: null, threadShown: false, editedAt: null, md: null, attachments: localAttachments,
      reactions: null, urls: null, callId: null, encryptedRaw: null, pinned: false, starred: null, updatedAt: 0,
      sentAs: clientMessageId(id),
    };
    await this.store.enqueueMessage(optimistic);
    await this.process();
    return id;
  }

  async process(): Promise<void> {
    if (this.inFlight) { this.rerun = true; return; }
    this.inFlight = true;
    try {
      do {
        this.rerun = false;
        this.asked = null;
        if (!(await this.runPass())) { this.later.again(this.asked); return; }
      } while (this.rerun);
      this.later.done();
    } finally {
      this.inFlight = false;
    }
  }

  async discard(id: string): Promise<void> {
    await this.store.deleteOutbox(id);
    await this.store.deleteOptimisticMessage(id);
  }

  async retry(id: string): Promise<void> {
    await this.store.rearm(id);
    this.explicitRetries.add(id);
    await this.process();
  }

  private async runPass(): Promise<boolean> {
    for (const row of await this.store.listToSend()) {
      const marker = clientMessageId(row.id);
      const explicit = this.explicitRetries.delete(row.id);
      if (explicit || this.attempted.has(row.id) || row.createdAt < this.startedAt) {
        const found = await this.findMine(row, marker);
        if (found === UNKNOWN) return false;
        if (found === AMBIGUOUS && !explicit) { await this.store.markFailed(row.id, DELIVERY_UNCERTAIN); continue; }
        if (found !== null && found !== AMBIGUOUS) { await this.delivered(row.id, row.rid, found); continue; }
      }
      this.attempted.add(row.id);
      let cardAttached = false;
      let accepted: string | null = null;
      let failed = false;
      try {
        const post = outgoingPost(row.rid, row.threadId, row.text);
        const message: Doc = {
          ...await composeWithQuote(this.client, this.directory, row.rid, post?.body ?? row.text, this.groupChat(row.rid) ? row.rid : null, post?.title), messagetype: 'RichText/Html', contenttype: 'text', clientmessageid: marker,
          imdisplayname: this.directory.shown(this.me.id),
        };
        const text = post?.body ?? row.text;
        const link = firstLink(replyTarget(row.rid, text)?.rest ?? text);
        if (link && youtubeId(link) && this.client.youtubeCard) {
          let timer: ReturnType<typeof setTimeout> | undefined;
          try {
            const late = new Promise<null>(resolve => { timer = setTimeout(() => resolve(null), 2000); });
            const card = await Promise.race([this.client.youtubeCard(row.rid, link, this.directory.shown(this.me.id)), late]);
            if (card) {
              const cardClientId = 'app-preview-card-ps' + endpointId().replaceAll('-', '');
              message.properties = { ...(message.properties as Doc), cards: JSON.stringify([{ ...card, cardClientId }]),
                links: JSON.stringify([{ '@type': 'http://schema.skype.com/HyperLink', itemid: '0', url: link, previewenabled: false }]) };
              message.content = String(message.content) + cardSpan(cardClientId);
              cardAttached = true;
            }
          } catch { /* use the regular preview */ } finally { clearTimeout(timer); }
        }
        accepted = await postMessage(this.client, row.rid, row.threadId, message);
      } catch (e) {
        if (deferred(e)) { this.asked = (e as TeamsError).retryAfter; return false; }
        failed = true;
        if (!uncertain(e)) {
          await this.store.markFailed(row.id, `Teams refused the message (${(e as TeamsError).status}).`);
          continue;
        }
      }
      const found = await this.findMine(row, marker);
      const shown = found !== UNKNOWN && found !== AMBIGUOUS && found !== null;
      if (shown) await this.delivered(row.id, row.rid, found);
      else if (accepted !== null) await this.accepted(row, accepted, marker);
      else if (found === UNKNOWN) return false;
      else if (failed && found === null && this.lostAgain(row.id)) return false;
      else { this.lost.delete(row.id); await this.store.markFailed(row.id, DELIVERY_UNCERTAIN); continue; }
      const server = shown ? str(found, 'id') : accepted;
      if (server !== null && !cardAttached) {
        const body = outgoingPost(row.rid, row.threadId, row.text)?.body ?? row.text;
        this.attachPreview(row.rid, server, replyTarget(row.rid, body)?.rest ?? body);
      }
    }
    return true;
  }

  private lostAgain(id: string): boolean {
    const sends = (this.lost.get(id) ?? 0) + 1;
    this.lost.set(id, sends);
    return sends < LOST_SENDS;
  }

  /** Settles once every preview started so far is written or given up. */
  previewsSettled(): Promise<void> {
    return this.previews;
  }

  /** Writes the first public link's preview on the sent message, as Teams'
   *  own clients do, given up after `previewWithin` ms or on any refusal. */
  private attachPreview(rid: string, server: string, text: string): void {
    const url = firstLink(text);
    if (url === null) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<null>((resolve) => { timer = setTimeout(() => resolve(null), this.previewWithin); });
    const work = Promise.race([this.describe(url).catch(() => null), late]).then(async (entry) => {
      clearTimeout(timer);
      if (entry === null) return;
      const target = await this.client.conversation(rid, ['messages', server, 'properties'], 'name=links');
      await this.client.chat('PUT', target, { links: JSON.stringify([entry]) });
    }).catch(() => {});
    this.previews = this.previews.then(() => work);
  }

  private async describe(url: string): Promise<Doc | null> {
    const ams = await this.client.ams();
    if (ams === null) return null;
    const id = youtubeId(url);
    const video = id === null ? null : youtubeVideo(id, await this.client.youtubeOembed(url).catch(() => null));
    const entry = video === null ? null : youtubeEntry(url, video, ams);
    return entry ?? linkEntry(url, await this.client.urlInfo(url));
  }

  private async delivered(localId: string, rid: string, message: Doc): Promise<void> {
    await this.ingest({ ...message, __rid: rid });
    await this.store.deleteOutbox(localId);
    await this.store.deleteOptimisticMessage(localId);
    this.attempted.delete(localId);
    this.lost.delete(localId);
  }

  /** Teams took the message as `server` and cannot show it yet: the row becomes
   *  that message, which Teams' own copy overwrites when it comes. */
  private async accepted(row: OutboxRow, server: string, marker: string): Promise<void> {
    await this.store.deleteOutbox(row.id);
    await this.store.deleteOptimisticMessage(row.id);
    await this.store.upsertMessage({
      id: `${row.rid}/${server}`, rid: row.rid, text: row.text, ts: Number(server), authorId: this.me.id, authorName: this.me.username,
      systemType: null, threadId: row.threadId, threadCount: 0, threadLast: null, threadShown: false, editedAt: null, md: null, attachments: null,
      reactions: null, urls: null, callId: null, encryptedRaw: null, pinned: false, starred: null, updatedAt: 1, sentAs: marker,
    });
    this.attempted.delete(row.id);
  }

  /** Only the row's own client id, from me, proves a delivery. Looked for since
   *  the row was queued, then in the newest page whatever its age: this device's
   *  clock may run ahead of Teams' by more than `CLOCK_SKEW_MS`. A chat Teams
   *  does not know (404) holds no message. */
  private async findMine(row: OutboxRow, marker: string): Promise<Doc | typeof UNKNOWN | typeof AMBIGUOUS | null> {
    const page = async (since: number) => {
      const body = (await this.client.chat('GET', await this.client.conversation(row.rid, ['messages'], `${VIEW}&pageSize=${CHECK_DEPTH}&startTime=${since}`))).body;
      const messages = Array.isArray(body.messages) ? (body.messages as Doc[]) : [];
      const mine = messages.find((m) => str(m, 'clientmessageid') === marker && mriOf(str(m, 'from') ?? '') === this.me.id);
      return { mine, full: messages.length >= CHECK_DEPTH };
    };
    try {
      const { mine, full } = await page(Math.max(0, row.createdAt - CLOCK_SKEW_MS));
      return mine ?? (await page(0)).mine ?? (full ? AMBIGUOUS : null);
    } catch (e) {
      if (e instanceof TeamsError && e.status === 404) return null;
      if (uncertain(e) || deferred(e)) {
        this.asked = e instanceof TeamsError ? e.retryAfter : null;
        return UNKNOWN;
      }
      return AMBIGUOUS;
    }
  }
}

/** How long a message just sent may stay unknown to the service's reads. */
const SETTLING_MS = 60_000;

/** Edit, delete, react and mark read; the rest of the action surface is refused. */
export class TeamsMessageActions {
  private readonly client: TeamsClient;
  private readonly ingest: Ingest;
  private readonly marked = new Map<string, number>();

  private readonly directory: TeamsDirectory;

  private readonly groupChat: (rid: string) => boolean;

  /** Every message Teams holds for a send shown once. */
  private readonly copies: (id: string) => Promise<string[]>;

  constructor(client: TeamsClient, ingest: Ingest, directory = new TeamsDirectory(), groupChat: (rid: string) => boolean = () => false,
    copies: (id: string) => Promise<string[]> = async (id) => [id]) {
    this.groupChat = groupChat;
    this.copies = copies;
    this.directory = directory;
    this.client = client;
    this.ingest = ingest;
  }

  private async refresh(rid: string, server: string): Promise<void> {
    try {
      const body = (await this.client.chat('GET', await this.client.conversation(rid, ['messages', server], VIEW))).body;
      await this.ingest({ ...body, __rid: rid });
    } catch {
      /* the live feed or the next catch-up brings the change */
    }
  }

  async edit(rid: string, mid: string, text: string): Promise<void> {
    const target = splitId(mid);
    if (!target) throw new TeamsError('message_id');
    for (const copy of await this.copies(mid)) await this.editOne(rid, copy, text);
    await this.refresh(rid, target.server);
  }

  private async editOne(rid: string, mid: string, text: string): Promise<void> {
    const target = splitId(mid);
    if (!target) throw new TeamsError('message_id');
    const url = await this.client.conversation(rid, ['messages', target.server]);
    const read = async () => (await this.client.chat('GET', await this.client.conversation(rid, ['messages', target.server], VIEW))).body;
    const current = await read().catch(async (e: unknown) => {
      if (!(e instanceof TeamsError) || e.status !== 404 || Date.now() - Number(target.server) >= SETTLING_MS) throw e;
      await new Promise((resolve) => setTimeout(resolve, 500));
      return read();
    });
    const replies = replyHtml(current);
    if (replies === null) throw new TeamsError('invalid_message');
    learnMentioned(current, this.directory);
    const post = outgoingPost(rid, null, text);
    const body = composeMessage(post?.body ?? withoutSubject(current, text), this.directory, post?.title, this.groupChat(rid) ? rid : null);
    body.content = this.client.expandEmojis(body.content);
    await this.client.chat('PUT', url, editPayload(current, body, replies));
  }

  async delete(rid: string, mid: string): Promise<void> {
    for (const copy of await this.copies(mid)) {
      const target = splitId(copy);
      if (!target) throw new TeamsError('message_id');
      await this.client.chat('DELETE', await this.client.conversation(rid, ['messages', target.server]));
    }
  }

  async react(rid: string, mid: string, emoji: string, put: boolean): Promise<void> {
    const target = splitId(mid);
    const key = reactionKey(emoji) ?? this.client.customReaction(emoji);
    if (!target) throw new TeamsError('message_id');
    if (!key) throw new TeamsError('reaction_not_supported');
    const url = await this.client.conversation(rid, ['messages', target.server, 'properties'], 'name=emotions');
    await this.client.chat(put ? 'PUT' : 'DELETE', url, { emotions: put ? { key, value: Date.now() } : { key } });
    await this.refresh(rid, target.server);
  }

  /** Pins or unpins a channel post, then re-reads it so its `pinned` property
   *  (and our flag) refreshes. `team` is the channel's parent team id. */
  async setPinned(team: string, rid: string, mid: string, on: boolean): Promise<void> {
    const target = splitId(mid);
    if (!target) throw new TeamsError('message_id');
    await this.client.setPinned(team, rid, target.server, on);
    await this.refresh(rid, target.server);
  }

  /** Moves my read horizon to the newer of `newest` and `listed` (the
   *  aggregator's last message id), never back, and clears Teams' "Mark as
   *  unread", a bookmark the horizon does not clear; answers the id marked. */
  async markRead(rid: string, newest: string | null, listed: number | null = null, entry: Doc | null = null): Promise<number | null> {
    const live = newest === null ? null : int({ id: splitId(newest)?.server }, 'id');
    const server = live === null ? listed : listed === null ? live : Math.max(live, listed);
    const before = this.marked.get(rid) ?? 0;
    if (server === null || (before >= server && !unreadAgain(entry, before))) return null;
    const url = await this.client.conversation(rid, ['properties'], 'name=consumptionhorizon');
    await this.client.chat('PUT', url, { consumptionhorizon: `${server};${Date.now()};${server}` });
    if (markedUnread(entry)) {
      const bookmark = await this.client.conversation(rid, ['properties'], 'name=consumptionHorizonBookmark');
      await this.client.chat('PUT', bookmark, { consumptionHorizonBookmark: `0;${Date.now()};0` });
    }
    this.marked.set(rid, server);
    return server;
  }
}
