/**
 * Block Kit: the blocks an app's message is made of, and the rich text Slack's
 * own composer writes, into the app's markdown; and who a message names,
 * wherever its blocks say it. Mirrors `rv_slack::blocks`.
 */

import { replaceSlackEmojis } from './emojis.ts';

type Doc = Record<string, unknown>;
type Mrkdwn = (text: string) => string;

const SAYS_MORE = new Set(['header', 'section', 'context', 'markdown', 'table', 'video', 'call', 'image']);
const SILENT = new Set(['divider', 'file', 'input', 'context_actions', '']);

const GIF_URL = /^https:\/\/([^/?#\\@:]+)(?::443)?(?:[/?#]|$)/i;

/**
 * A GIF on Giphy's or Tenor's hosts, the only images from outside Slack that
 * are fetched: they go without the session's credentials. Mirrors `is_gif_host`
 * in `rv-slack`. A regex, not `new URL`: React Native's polyfill reads
 * `https://evil.example/@giphy.com` as host `giphy.com` (`provider-api/src/origin.ts`).
 */
export function isGifHost(url: unknown): boolean {
  if (typeof url !== 'string') return false;
  const host = GIF_URL.exec(url)?.[1]?.toLowerCase();
  if (host === undefined) return false;
  const on = (domain: string) => host === domain || host.endsWith(`.${domain}`);
  return on('giphy.com') || on('tenor.com');
}

export function unescape(text: string): string {
  return text.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
}

/**
 * What a message or an attachment says. Its blocks win over `text` where an
 * app wrote them, `text` being then the notification's summary; the composer's
 * own rich text says the same as `text`, and is read only without it.
 */
export function blocksBody(holder: Doc, text: string, mrkdwn: Mrkdwn): string {
  const blocks = docs(holder.blocks);
  if (text === '' || blocks.some((b) => SAYS_MORE.has(str(b.type)) && block(b, mrkdwn) !== '')) {
    const shown = lines(blocks.map((b) => block(b, mrkdwn)));
    if (shown !== '') return shown;
  }
  return mrkdwn(text);
}

function lines(parts: string[]): string {
  return parts.filter((p) => p.trim() !== '').join('\n');
}

function block(b: Doc, mrkdwn: Mrkdwn): string {
  const type = str(b.type);
  switch (type) {
    case 'rich_text':
      return lines(docs(b.elements).map((e) => rich(e, mrkdwn)));
    case 'header':
      return styled(object(b.text, mrkdwn), { bold: true });
    case 'section':
      return lines([object(b.text, mrkdwn), ...docs(b.fields).map((f) => object(f, mrkdwn)), button(b.accessory, mrkdwn)]);
    case 'context':
      return docs(b.elements).map((e) => object(e, mrkdwn)).filter((said) => said !== '').join(' ');
    case 'actions':
      return docs(b.elements).map((e) => button(e, mrkdwn)).filter((said) => said !== '').join(' ');
    case 'markdown':
      return str(b.text).trim();
    case 'image':
      return isGifHost(b.image_url) ? '' : link(str(b.image_url), object(b.title, mrkdwn) || str(b.alt_text), mrkdwn);
    case 'video':
      return lines([link(str(b.title_url) || str(b.video_url), object(b.title, mrkdwn) || str(b.alt_text), mrkdwn), object(b.description, mrkdwn)]);
    case 'call': {
      const call = record(record(b.call)?.v1);
      return link(str(call?.join_url), str(call?.name), mrkdwn);
    }
    case 'table':
      return lines(list(b.rows).map((row) => docs(row).map((cell) => tableCell(cell, mrkdwn)).join(' | ')));
    default:
      return SILENT.has(type) ? '' : `[${type.replace(/_/g, ' ')}]`;
  }
}

function tableCell(cell: Doc, mrkdwn: Mrkdwn): string {
  if (str(cell.type) === 'rich_text') return block(cell, mrkdwn).replace(/\n/g, ' ');
  const said = cell.text ?? cell.value;
  return typeof said === 'string' || typeof said === 'number' ? String(said) : '';
}

/** A text object: mrkdwn converted, plain text kept as it is written. */
function object(value: unknown, mrkdwn: Mrkdwn): string {
  const v = record(value);
  if (v === null) return '';
  if (v.type === 'mrkdwn') return mrkdwn(str(v.text)).trim();
  return v.type === 'plain_text' ? replaceSlackEmojis(unescape(str(v.text))).trim() : '';
}

/** A button that opens a page, as a link; one that answers its app has no use here. */
function button(value: unknown, mrkdwn: Mrkdwn): string {
  const b = record(value);
  return b === null || str(b.url) === '' ? '' : link(str(b.url), object(b.text, mrkdwn), mrkdwn);
}

function link(url: string, label: string, mrkdwn: Mrkdwn): string {
  const escaped = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/\n/g, ' ');
  if (url === '') return label;
  const target = escaped(url).replace(/\|/g, '%7C');
  return mrkdwn(label === '' ? `<${target}>` : `<${target}|${escaped(label)}>`);
}

/** One part of a `rich_text` block. */
function rich(part: Doc, mrkdwn: Mrkdwn): string {
  const inner = (v: Doc) => docs(v.elements).map((e) => inline(e, mrkdwn)).join('');
  switch (part.type) {
    case 'rich_text_list': {
      const indent = '  '.repeat(Math.min(count(part.indent), 8));
      const from = count(part.offset) + 1;
      return lines(docs(part.elements).map((item, i) => `${indent}${part.style === 'ordered' ? `${from + i}.` : '-'} ${inner(item)}`));
    }
    case 'rich_text_quote':
      return inner(part).replace(/\n$/, '').split('\n').map((line) => `> ${line}`).join('\n');
    case 'rich_text_preformatted':
      return `\`\`\`\n${docs(part.elements).map((e) => str(e.text) || str(e.url)).join('').replace(/\n+$/, '')}\n\`\`\``;
    default:
      return inner(part).replace(/\n+$/, '');
  }
}

function inline(e: Doc, mrkdwn: Mrkdwn): string {
  const style = record(e.style);
  const said = (): string => {
    switch (e.type) {
      case 'user':
        return mrkdwn(`<@${str(e.user_id)}>`);
      case 'usergroup':
        return mrkdwn(`<!subteam^${str(e.usergroup_id)}>`);
      case 'channel':
        return mrkdwn(`<#${str(e.channel_id)}>`);
      case 'broadcast':
        return mrkdwn(`<!${str(e.range)}>`);
      case 'emoji':
        return mrkdwn(`:${str(e.name)}:${typeof e.skin_tone === 'number' ? `:skin-tone-${e.skin_tone}:` : ''}`);
      case 'date':
        return str(e.fallback) || instant(e.timestamp);
      case 'color':
        return str(e.value);
      default:
        return str(e.text) || str(e.fallback);
    }
  };
  if (e.type === 'link') return styled(link(str(e.url), str(e.text), mrkdwn), style === null ? null : { ...style, code: false });
  return styled(said(), style);
}

function instant(seconds: unknown): string {
  if (typeof seconds !== 'number') return '';
  const at = new Date(seconds * 1000);
  return Number.isNaN(at.getTime()) ? '' : `${at.toISOString().slice(0, 16).replace('T', ' ')} UTC`;
}

const MARKS = [['code', '`'], ['strike', '~~'], ['italic', '_'], ['bold', '**']] as const;

/** The text in its style's marks, line by line, the space around it left outside them. */
function styled(text: string, style: Doc | null): string {
  const marks = MARKS.filter(([key]) => style?.[key] === true).map(([, mark]) => mark);
  if (marks.length === 0) return text;
  return text
    .split('\n')
    .map((line) => {
      const said = line.trim();
      if (said === '') return line;
      const at = line.indexOf(said);
      return line.slice(0, at) + marks.reduce((inner: string, mark) => mark + inner + mark, said) + line.slice(at + said.length);
    })
    .join('\n');
}

/** The people and user groups named, and whether the whole room is. */
export type Named = { users: Set<string>; groups: Set<string>; everyone: boolean };

/**
 * Every name in `values`: mrkdwn's `<@U1>`, `<!subteam^S1>` and `<!here>`,
 * their label or not, and rich text's own elements. Text the composer marks as
 * plain names no one, whatever it spells.
 */
export function named(...values: unknown[]): Named {
  const out: Named = { users: new Set(), groups: new Set(), everyone: false };
  const walk = (value: unknown): void => {
    if (typeof value === 'string') {
      for (const [, user, group, all] of value.matchAll(/<(?:@([^<>|\n]+)|!subteam\^([^<>|\n]+)|!(here|channel|everyone))(?=[>|])/g)) {
        if (user !== undefined) out.users.add(user);
        if (group !== undefined) out.groups.add(group);
        if (all !== undefined) out.everyone = true;
      }
      return;
    }
    if (Array.isArray(value)) return value.forEach(walk);
    const v = record(value);
    if (v === null) return;
    switch (v.type) {
      case 'text':
      case 'plain_text':
      case 'raw_text':
        return;
      case 'broadcast':
        out.everyone = true;
        return;
      case 'usergroup':
        if (str(v.usergroup_id) !== '') out.groups.add(str(v.usergroup_id));
        return;
      default:
        if (v.type === 'user' && str(v.user_id) !== '') out.users.add(str(v.user_id));
        else Object.values(v).forEach(walk);
    }
  };
  values.forEach(walk);
  return out;
}

/** Whether a message names me, a group I am in, or the whole room. */
export function namesMe(message: Doc, me: string, inGroup: (id: string) => boolean): boolean {
  const { users, groups, everyone } = named(message.text, message.blocks);
  return everyone || users.has(me) || [...groups].some(inGroup);
}

function list(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

function docs(value: unknown): Doc[] {
  return list(value).flatMap((item) => {
    const doc = record(item);
    return doc === null ? [] : [doc];
  });
}

function record(value: unknown): Doc | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Doc) : null;
}

function str(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function count(value: unknown): number {
  return typeof value === 'number' && Number.isInteger(value) && value > 0 ? Math.min(value, 100_000) : 0;
}
