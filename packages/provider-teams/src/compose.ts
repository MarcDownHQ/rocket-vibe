/**
 * What a message is sent and edited as: typed markdown to the HTML Teams'
 * composer stores, with its mentions, and the parts of an edited message that
 * stay. Mirrors `crates/rv-teams/src/compose.rs`.
 */

import { TeamsError } from './auth.ts';
import { attribute, blocks, elements, isItem, nextTag, withoutElements, type Tag } from './html.ts';
import { plain, protect } from './marks.ts';
import {
  TeamsDirectory, convert, decodeEntities, htmlToMarkdown, isHtml, mentionToken, mentionsOf, replyHtml, spellMentions, str, subject,
  withoutSubject,
} from './translate.ts';

type Doc = Record<string, unknown>;

export const escape = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

export function cardSpan(id: string): string {
  return `<span class="inline-compose-card" itemid="${id}" itemscope="" itemtype="http://schema.skype.com/InputExtension"><span itemprop="cardId" content="${id}"></span></span>`;
}

function rows(value: unknown): Doc[] {
  try {
    const items: unknown = typeof value === 'string' ? JSON.parse(value) : value;
    return Array.isArray(items) ? items.filter((v): v is Doc => !!v && typeof v === 'object') : [];
  } catch { return []; }
}

/** An edit's request: the parts of the message the new text leaves as they
 *  were keep their own HTML, and so does what the text never showed (clips,
 *  stickers, quotes, cards), next to the words that changed. */
export function composeEdit(current: Doc, title: string | undefined, text: string, directory: TeamsDirectory, everyone: string | null = null): Doc {
  const kind = str(current, 'messagetype');
  if (kind !== null && !['Text', 'RichText', 'RichText/Html'].includes(kind)) throw new TeamsError('not_editable');
  if (replyHtml(current) === null) throw new TeamsError('invalid_message');
  const old = (current.properties ?? {}) as Doc;
  const item = (row: Doc) => str(row, 'itemid') ?? (typeof row.itemid === 'number' ? String(row.itemid) : null);

  const { before, changed, after } = keep(current, title === undefined ? withoutSubject(current, text) : text, directory);
  const still = new Set(tags(before + after).filter((tag) => isItem(tag.text, 'Mention')).map((tag) => attribute(tag.text, 'itemid')));
  const numbers = [...still].filter((id) => /^\d+$/.test(id ?? '')).map(Number);
  const { html, mentions } = mentionSpans(changed, directory, everyone, Math.max(-1, ...numbers) + 1);
  const people = [...rows(old.mentions).filter((row) => still.has(item(row))), ...mentions];
  let content = before + html + after;

  const urls = new Set(tags(content).filter((tag) => tag.name === 'a').map((tag) => decodeEntities(attribute(tag.text, 'href') ?? '')));
  const properties: Doc = { edittime: String(Date.now()) };
  for (const [name, value] of Object.entries(old)) {
    if (['files', 'qtdMsgs', 'importance'].includes(name) || name.startsWith('originalMessageContext')) properties[name] = value;
  }
  if (people.length > 0) properties.mentions = JSON.stringify(people);
  const shown = title ?? subject(current);
  if (shown !== null) properties.subject = escape(shown);
  const links = rows(old.links).filter((row) => typeof row.url === 'string' && urls.has(row.url));
  if (links.length > 0) properties.links = JSON.stringify(links);
  const dismissed = links.some((link) => link.previewenabled === false);
  const cards = rows(old.cards).filter((card) => {
    const id = str(card, 'cardClientId');
    if (dismissed || !id?.startsWith('app-preview-card-')) return true;
    content = withoutElements(content, (tag) => attribute(tag, 'itemid') === id);
    return false;
  });
  if (cards.length > 0) properties.cards = JSON.stringify(cards);
  return { id: current.id, amsreferences: current.amsreferences, content, properties, messagetype: 'RichText/Html', contenttype: 'text' };
}

/** An edited message's HTML: what stays before and after the lines that
 *  changed, and those lines composed. */
function keep(current: Doc, text: string, directory: TeamsDirectory): { before: string; changed: string; after: string } {
  const composed = toBlocks(protect(text));
  const old = isHtml(current) ? blocks(str(current, 'content') ?? '') : [];
  const mentions = mentionsOf(current);
  const lines = (shown: string) => (shown === '' ? [] : spellMentions(shown, (token) => directory.byToken(token)).split('\n').map((line) => line.trimEnd()));
  const shown = (part: string[]) => lines(convert(part.join(''), mentions).text);
  const blank = (block: string) => shown([block]).length === 0 && undrawn(block) === '';
  const splits = (line: number) => composed.some((block) => block.from < line && line < block.to);
  const blanksFrom = (all: string[], at: number) => { let n = at; while (n < all.length && all[n] === '') n += 1; return n - at; };
  const blanksTo = (all: string[], at: number, low = 0) => { let n = at; while (n > low && all[n - 1] === '') n -= 1; return at - n; };
  const same = (a: string[], b: string[], at: number) => at >= 0 && a.every((line, i) => b[at + i] === line);

  const was = shown(old), now = lines(text);
  let head = 0, top = 0;
  for (let count = old.length; count > 0; count -= 1) {
    const part = shown(old.slice(0, count));
    if (part.length <= now.length && same(part, was, 0) && same(part, now, 0) && !splits(part.length)) {
      head = count;
      top = part.length;
      break;
    }
  }
  if (was.length === 0) head = old.findLastIndex((block) => /^<blockquote\b/i.test(block)) + 1;
  const under = blanksFrom(now, top);
  if (top > 0 && under !== blanksFrom(was, top)) while (head > 0 && blank(old[head - 1]!)) head -= 1;
  else top += under;
  let tail = old.length, bottom = now.length;
  for (let from = head; from < old.length; from += 1) {
    const part = shown(old.slice(from));
    const start = now.length - part.length;
    if (start >= top && same(part, was, was.length - part.length) && same(part, now, start) && !splits(start)) {
      tail = from;
      bottom = start;
      break;
    }
  }
  const over = blanksTo(now, bottom, top);
  if (bottom < now.length && over !== blanksTo(was, was.length - (now.length - bottom))) while (tail < old.length && blank(old[tail]!)) tail += 1;
  else bottom -= over;
  const before = old.slice(0, head).join(''), after = old.slice(tail).join('');
  const changed = composed.filter((block) => top <= block.from && block.to <= bottom).map((block) => plain(block.html)).join('')
    + undrawn(old.slice(head, tail).join(''));
  return { before, changed: before + changed + after === '' ? '<p></p>' : changed, after };
}

const LAYOUT: ReadonlySet<string> = new Set([
  'p', 'div', 'br', 'hr', 'b', 'strong', 'i', 'em', 'u', 's', 'strike', 'del', 'code', 'pre', 'codeblock',
  'blockquote', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'ul', 'ol', 'li', 'a', 'table', 'thead', 'tbody', 'tfoot',
  'tr', 'td', 'th', 'col', 'colgroup', 'font', 'sub', 'sup',
]);

/** What a message's HTML holds that its text does not show, in its order. */
export function undrawn(html: string): string {
  const wanted = ({ name, text }: Tag): boolean => {
    const item = (...kinds: string[]) => kinds.some((kind) => isItem(text, kind));
    switch (name) {
      case 'img': return !item('Emoji', 'CustomEmoji', 'EmojiAsImage');
      case 'blockquote': return item('Reply', 'Forward');
      case 'video': case 'audio': case 'iframe': case 'object': case 'embed': return true;
      case 'span': return attribute(text, 'itemtype') !== null && !item('Mention');
      case '': case 'at': case 'customemoji': case 'script': case 'style': return false;
      default: return !LAYOUT.has(name);
    }
  };
  return elements(html, wanted).filter(({ tag, html: element }) => LAYOUT.has(tag.name) || htmlToMarkdown(element) === '').map((e) => e.html).join('');
}

function tags(html: string): Tag[] {
  const out: Tag[] = [];
  for (let tag = nextTag(html, 0); tag !== null; tag = nextTag(html, tag.end)) out.push(tag);
  return out;
}

/** Typed markdown as the HTML Teams' own composer stores and renders: code
 *  blocks, headings, lists, quotes, tables, then bold, italic, strikethrough,
 *  inline code and links inside each line; anything else stays text. A blank
 *  line between two paragraphs is a `&nbsp;` one, an empty `<p>` having no
 *  height in Teams; around the other blocks it only separates. */
export function toHtml(text: string): string {
  return toBlocks(text).map((block) => block.html).join('') || '<p></p>';
}

/** A block of a message's HTML, and the lines of its text it stands for. */
type Block = { from: number; to: number; html: string };

function toBlocks(text: string): Block[] {
  const lines = text.split('\n');
  const nextShown = (from: number) => {
    while (from < lines.length && lines[from]!.trim() === '') from++;
    return from;
  };
  const out: Block[] = [];
  let afterParagraph = false;
  for (let i = 0; i < lines.length;) {
    const from = i;
    const line = lines[i++]!;
    const trimmed = line.trimStart();
    if (trimmed === '') {
      const next = nextShown(i);
      if (afterParagraph && next < lines.length && !startsBlock(lines, next)) out.push({ from, to: i, html: '<p>&nbsp;</p>' });
      continue;
    }
    afterParagraph = false;
    let html = '';
    const heading = HEADING.exec(trimmed), quote = quoted(trimmed), item = listItem(line), header = tableHeader(lines, from);
    if (trimmed.startsWith('```')) {
      const code: string[] = [];
      while (i < lines.length && !lines[i]!.trimStart().startsWith('```')) code.push(escape(lines[i++]!));
      i = Math.min(i + 1, lines.length);
      html = `<pre><code>${code.join('\n')}</code></pre>`;
    } else if (heading) {
      const level = heading[1]!.length;
      html = `<h${level}>${inline(heading[2]!)}</h${level}>`;
    } else if (quote !== null) {
      const parts = [inline(quote)];
      for (let more = quoted(lines[i]?.trimStart() ?? ''); more !== null; more = quoted(lines[i]?.trimStart() ?? '')) {
        parts.push(inline(more));
        i++;
      }
      html = `<blockquote><p>${parts.join('<br>')}</p></blockquote>`;
    } else if (item) {
      const items = [item];
      for (;;) {
        const at = nextShown(i);
        const next = listItem(lines[at] ?? '');
        if (!next || (!nestsIn(next, item.indent) && (next.number === null) !== (item.number === null))) break;
        items.push(next);
        i = at + 1;
      }
      while (items.length > 0) html += list(items);
    } else if (header) {
      const rows = [header];
      i++;
      for (let row = tableCells(lines[i] ?? ''); row; row = tableCells(lines[i] ?? '')) {
        rows.push(row);
        i++;
      }
      const cells = (row: string[]) => header.map((_, at) => `<td><p>${inline(row[at] ?? '')}</p></td>`).join('');
      html = `<table itemprop="copy-paste-table"><tbody>${rows.map((row) => `<tr>${cells(row)}</tr>`).join('')}</tbody></table>`;
    } else {
      html = `<p>${inline(line)}</p>`;
      afterParagraph = true;
    }
    out.push({ from, to: i, html });
  }
  return out;
}

const HEADING = /^(#{1,6}) (.*)$/;

const quoted = (line: string): string | null => (line.startsWith('> ') ? line.slice(2) : line === '>' ? '' : null);

function startsBlock(lines: string[], at: number): boolean {
  const line = lines[at]!.trimStart();
  return line.startsWith('```') || HEADING.test(line) || quoted(line) !== null || listItem(lines[at]!) !== null || tableHeader(lines, at) !== null;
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

/** A list item's line: how far it is indented, its number in an ordered list
 *  and its text. */
type Item = { indent: number; number: number | null; text: string };

const nestsIn = (item: Item, indent: number) => item.indent >= indent + 2;

function listItem(line: string): Item | null {
  const text = line.trimStart();
  const indent = [...line.slice(0, line.length - text.length)].reduce((n, c) => n + (c === '\t' ? 4 : 1), 0);
  if (text.startsWith('- ') || text.startsWith('* ')) return { indent, number: null, text: text.slice(2) };
  const m = /^(\d{1,9})\. (.*)$/.exec(text);
  return m ? { indent, number: Number(m[1]), text: m[2]! } : null;
}

/** The list `items` starts with, taken off it, each item holding the lists
 *  indented under it. */
function list(items: Item[]): string {
  const { indent, number: first } = items[0]!;
  const tag = first === null ? 'ul' : 'ol';
  let html = first === null || first === 1 ? `<${tag}>` : `<${tag} start="${first}">`;
  while (items[0] && (items[0].number === null) === (first === null) && items[0].indent + 1 >= indent) {
    const item = items.shift()!;
    html += `<li>${inline(item.text)}`;
    while (items[0] && nestsIn(items[0], item.indent)) html += list(items);
    html += '</li>';
  }
  return `${html}</${tag}>`;
}

/** The word a mention of everyone in a group chat is typed as, and the name it is sent with. */
export const EVERYONE = 'Everyone';

export function composeMessage(text: string, directory: TeamsDirectory, title?: string, everyone: string | null = null) {
  const { html: content, mentions } = mentionSpans(toHtml(text), directory, everyone, 0);
  const properties = {
    ...(mentions.length ? { mentions: JSON.stringify(mentions) } : {}),
    ...(title !== undefined ? { subject: escape(title) } : {}),
  };
  return { content, ...(Object.keys(properties).length ? { properties } : {}) };
}

/** `html` with the people its text names as mentions, numbered from `first`,
 *  and their `properties.mentions` rows. */
function mentionSpans(source: string, directory: TeamsDirectory, everyone: string | null, first: number): { html: string; mentions: Doc[] } {
  const people = new Map<string, {mri: string; name: string} | null>();
  if (source.includes('@')) {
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
  const html = source.split(/(<[^>]+>)/).map((part) => {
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
        const itemid = first + mentions.length;
        mentions.push({ '@type': schema, itemid, mri: everyone, mentionType: 'everyone', displayName: EVERYONE });
        out += part.slice(start, at) + `<span itemtype="${schema}" itemscope="" itemid="${itemid}">${EVERYONE}</span>`;
        start = at + 1 + EVERYONE.length;
        continue;
      }
      if (!key || !person) continue;
      out += part.slice(start, at) + person.name.split(/\s+/).map(displayName => {
        const itemid = first + mentions.length;
        mentions.push({ '@type': schema, itemid, mri: person.mri, mentionType: 'person', displayName });
        return `<span itemtype="${schema}" itemscope="" itemid="${itemid}">${escape(displayName)}</span>`;
      }).join('&nbsp;');
      start = at + 1 + key.length;
    }
    return out + part.slice(start);
  }).join('');
  return { html, mentions };
}

/** Stands for a finished piece of a line, code or a link, while the emphasis
 *  around it is read. */
const PIECE = '\ufdef';

/** One line's inline marks: `code` first (kept verbatim), then links, then
 *  bold, italic and strikethrough on the escaped text. */
function inline(line: string): string {
  const parts = line.replaceAll(PIECE, '').split('`');
  const codes: string[] = [];
  const text = parts.map((part, i) => {
    if (i % 2 === 0) return part;
    if (parts.length - 1 <= i) return '`' + part;
    codes.push(`<code>${escape(part)}</code>`);
    return PIECE;
  }).join('');
  const pieces: string[] = [];
  let out = '';
  let from = 0;
  for (let open = text.indexOf('['); open >= 0; open = text.indexOf('[', open)) {
    const link = linkAt(text, open);
    if (link === null) {
      open += 1;
      continue;
    }
    out += prose(text.slice(from, open), pieces, codes) + PIECE;
    const href = escape(link.href);
    pieces.push(`<a href="${href}">${putBack(link.label.trim() === '' ? href : emphasis(escape(link.label)), codes)}</a>`);
    from = open = link.end;
  }
  out += prose(text.slice(from), pieces, codes);
  return putBack(emphasis(out), pieces);
}

function putBack(text: string, pieces: string[]): string {
  return text.replaceAll(PIECE, () => pieces.shift() ?? '');
}

/** The `[label](address)` opening at `open`: its label, its web address and
 *  where it ends. Brackets and parentheses are read in pairs. */
function linkAt(text: string, open: number): { label: string; href: string; end: number } | null {
  const close = pair(text.slice(open), '[', ']');
  if (close < 0) return null;
  const word = /^\(https?:\/\/[^\s\ufdef]*/.exec(text.slice(open + close + 1))?.[0];
  if (word === undefined) return null;
  const paired = pair(word, '(', ')');
  const end = paired < 0 ? word.indexOf(')') : paired;
  return end < 0 ? null : { label: text.slice(open + 1, open + close), href: word.slice(1, end), end: open + close + end + 2 };
}

/** Where the bracket `text` starts with is closed, -1 when it is not. */
function pair(text: string, open: string, close: string): number {
  let depth = 0;
  for (let at = 0; at < text.length; at += 1) {
    depth += text[at] === open ? 1 : text[at] === close ? -1 : 0;
    if (depth === 0) return at;
  }
  return -1;
}

/** Text between links: escaped, its bare addresses made links. */
function prose(text: string, pieces: string[], codes: string[]): string {
  let out = '';
  let start = 0;
  const write = (words: string) => {
    pieces.push(...codes.splice(0, words.split(PIECE).length - 1));
    out += escape(words);
  };
  for (const match of text.matchAll(/https?:\/\/[^\s<>"\ufdef]+/gi)) {
    const before = text[match.index - 1];
    if (match.index < start || wordChar(before)) continue;
    const slanted = opensUnderscore(text.slice(start, match.index));
    if (before === '_' && !(slanted && match[0].endsWith('_'))) continue;
    let href = match[0].replace(slanted ? /[.,;:!?'’»*~_]+$/ : /[.,;:!?'’»*~]+$/, '');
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
    write(text.slice(start, match.index));
    out += PIECE;
    pieces.push(`<a href="${escaped}">${escaped}</a>`);
    start = match.index + href.length;
  }
  write(text.slice(start));
  return out;
}

/** Whether `text` leaves an italic or bold `_` open. */
function opensUnderscore(text: string): boolean {
  const left = wrap(wrap(text, '__', 'b'), '_', 'i');
  return findMark(left, '__', true) >= 0 || findMark(left, '_', true) >= 0;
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
