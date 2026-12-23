/**
 * What a message is sent and edited as: typed markdown to the HTML Teams'
 * composer stores, with its mentions, and the parts of an edited message that
 * stay. Mirrors `crates/rv-teams/src/compose.rs`.
 */

import { plain } from './marks.ts';
import { TeamsDirectory, mentionToken, retainedImages, str, subject } from './translate.ts';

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
  const content = plain(toHtml(text)).split(/(<[^>]+>)/).map((part) => {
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

/** One line's inline marks: `code` first (kept verbatim), then links, then
 *  bold, italic and strikethrough on the escaped text. */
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
