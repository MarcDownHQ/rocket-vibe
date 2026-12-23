/**
 * Bot cards: a `RichText/Media_Card` message (Workflows, connectors, bots)
 * carries its Bot Framework activity base64 in `<Swift b64="…">`, and any
 * other message its cards in `properties.cards`. They become the Rocket.Chat
 * card attachments the apps draw: a title, markdown text, fields, links, a
 * color; a card nobody here knows still shows its words and its links.
 * Mirrors `rv-teams/src/cards.rs`.
 */

import { decodeEntities } from './entities.ts';
import { attribute, elementEnd, isItem, nextTag } from './html.ts';
import { VOICE, audio, image, objectView } from './media.ts';
import { htmlToMarkdown } from './translate.ts';

/** What a card shows when it holds no word of its own. */
const UNNAMED = 'Card';

type Doc = Record<string, unknown>;
type Field = { title: string; value: string; short: false };

const doc = (v: unknown): Doc | null => (v !== null && typeof v === 'object' && !Array.isArray(v) ? (v as Doc) : null);
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const text = (v: unknown, key: string): string | null => {
  const value = doc(v)?.[key];
  return typeof value === 'string' && value.trim() !== '' ? value.trim() : null;
};

function parsed(json: string): unknown {
  try { return JSON.parse(json) as unknown; } catch { return undefined; }
}

/** A `RichText/Media_Card` message's text and cards; null when its payload
 *  cannot be read. */
export function cardActivity(content: string): { text: string; cards: Doc[] } | null {
  const activity = doc(payload(content));
  if (activity === null) return null;
  const words = text(activity, 'text');
  const html = text(activity, 'textFormat')?.toLowerCase() === 'xml';
  const cards = list(activity.attachments).flatMap((a) => {
    const shown = doc(a)?.content == null ? null : card(text(a, 'contentType') ?? '', doc(a)?.content);
    return shown === null ? [] : [shown];
  });
  return { text: words === null ? '' : html ? htmlToMarkdown(words) : named(words), cards };
}

function payload(content: string): unknown {
  const match = /b64="([^"]*)"/.exec(content);
  if (!match) {
    const from = content.indexOf('{'), to = content.lastIndexOf('}');
    const json = from < 0 || to < from ? '' : content.slice(from, to + 1);
    return parsed(json) ?? parsed(decodeEntities(json));
  }
  try {
    const b64 = (match[1] ?? '').replace(/[\s=]/g, '');
    const binary = globalThis.atob(b64 + '='.repeat((4 - (b64.length % 4)) % 4));
    let escaped = '';
    for (let i = 0; i < binary.length; i++) escaped += `%${binary.charCodeAt(i).toString(16).padStart(2, '0')}`;
    return JSON.parse(decodeURIComponent(escaped));
  } catch {
    return null;
  }
}

/** The cards a message's `properties.cards` carry, `shown` being the text they
 *  stand beside: the card of a link's preview is left out, the apps drawing
 *  that preview themselves, and a Loop component whose link the text already
 *  holds. */
export function listedCards(rows: readonly unknown[], shown: string): Doc[] {
  return rows.flatMap((row) => {
    if (text(row, 'cardClientId')?.startsWith('app-preview-card-') && shown.includes('https://')) return [];
    if (doc(row)?.content == null) return [];
    const content = whole(doc(row)?.content);
    const page = text(content, 'componentUrl');
    if (page?.startsWith('https://')) {
      return shown.includes(page.split(/[?#]/)[0]!) ? [] : [{ title: 'Loop component', title_link: page }];
    }
    const drawn = card(text(row, 'contentType') ?? '', content);
    return drawn === null ? [] : [drawn];
  });
}

/** A card's content, which may be written as a JSON string. */
function whole(content: unknown): unknown {
  return typeof content === 'string' ? parsed(content) ?? content : content;
}

function card(kind: string, body: unknown): Doc | null {
  const content = whole(body), out = new Card();
  switch (kind.replace(/^application\/vnd\.microsoft\./, '').replace(/^teams\./, '')) {
    case 'card.adaptive':
      out.walk(doc(content)?.body);
      out.actions(doc(content)?.actions);
      if (out.isEmpty()) out.line(text(content, 'fallbackText'), false);
      break;
    case 'card.hero': case 'card.thumbnail': out.hero(content); break;
    case 'card.o365connector': out.connector(content); break;
    case 'card.audio': {
      const url = list(doc(content)?.media).map((m) => text(m, 'url')).find((u) => u !== null) ?? null;
      if (url === null) return null;
      if (objectView(url) !== null) return audio(url);
      out.any(content);
      out.addLink(VOICE, url);
      break;
    }
    default: {
      const picture = gif(content);
      if (picture !== null) return picture;
      out.any(content);
    }
  }
  return out.finish();
}

/** A Tenor GIF, a card of nothing but `{dimensions, images: [{url, alt}]}`. */
function gif(content: unknown): Doc | null {
  const picture = list(doc(content)?.images)[0], dimensions = doc(doc(content)?.dimensions);
  const url = text(picture, 'url'), width = dimensions?.width, height = dimensions?.height;
  if (!url?.startsWith('https://') || typeof width !== 'number' || (text(content, 'title') ?? text(content, 'text')) !== null) return null;
  return { ...image(url, text(picture, 'alt') ?? 'GIF', width, typeof height === 'number' ? height : null), title_link: url };
}

/** A card's words with each mention, `<at>` or Skype's span, as `@name`. */
function named(words: string): string {
  let out = '', from = 0;
  for (let tag = nextTag(words, from); tag !== null; tag = nextTag(words, from)) {
    out += words.slice(from, tag.start);
    if (!tag.closing && (tag.name === 'at' || (isItem(tag.text, 'Mention') && attribute(tag.text, 'itemid') !== null))) {
      const [inside, end] = elementEnd(words, tag);
      let name = '', at = tag.end;
      for (let inner = nextTag(words, at); inner !== null && inner.end <= inside; inner = nextTag(words, at)) {
        name += words.slice(at, inner.start);
        at = inner.end;
      }
      name += words.slice(at, inside);
      out += `@${decodeEntities(name).trim().replace(/^@+/, '')}`;
      from = end;
    } else {
      out += words.slice(tag.start, tag.end);
      from = tag.end;
    }
  }
  return out + words.slice(from);
}

/** An Adaptive Card container style as the card's edge color. */
const STYLE_COLORS: Record<string, string> = { good: '#2eb886', attention: '#e01e5a', warning: '#daa038', accent: '#0078d4' };

function heading(block: unknown): boolean {
  const is = (key: string, values: string[]) => values.includes((text(block, key) ?? '').toLowerCase());
  return is('weight', ['bolder']) || is('size', ['medium', 'large', 'extralarge']);
}

function link(title: string | null, url: string | null): string | null {
  if (!url || !/^https?:\/\//.test(url)) return null;
  return title ? `[${title.replace(/[[\]]/g, '')}](${url})` : url;
}

class Card {
  title: string | null = null;
  lines: string[] = [];
  fields: Field[] = [];
  links: string[] = [];
  /** What the buttons that only the bot answers say, for a card of nothing else. */
  buttons: string[] = [];
  color: string | null = null;
  icon: string | null = null;

  isEmpty(): boolean {
    return this.title === null && this.lines.length === 0 && this.fields.length === 0 && this.links.length === 0;
  }

  addLink(title: string | null, url: string | null): void {
    const made = link(title, url);
    if (made) this.links.push(made);
  }

  line(words: string | null, isHeading: boolean): void {
    if (!words) return;
    const line = named(words);
    if (isHeading && this.title === null && this.lines.length === 0) {
      this.title = (/^\*\*([\s\S]*)\*\*$/.exec(line)?.[1] ?? line).trim();
    } else this.lines.push(line);
  }

  field(title: string | null, value: string | null): void {
    if (title) this.fields.push({ title: named(title), value: named(value ?? ''), short: false });
  }

  walk(body: unknown): void {
    for (const item of list(body)) {
      if (doc(item)?.isVisible === false) continue;
      if (this.color === null) this.color = STYLE_COLORS[(text(item, 'style') ?? '').toLowerCase()] ?? null;
      switch (text(item, 'type')) {
        case 'TextBlock': this.line(text(item, 'text'), heading(item)); break;
        case 'Image': this.setIcon(text(item, 'url')); break;
        case 'RichTextBlock': {
          const runs = list(doc(item)?.inlines).map((r) => (typeof r === 'string' ? r : (text(r, 'text') ?? ''))).join('').trim();
          this.line(runs === '' ? null : runs, false);
          break;
        }
        case 'FactSet': for (const f of list(doc(item)?.facts)) this.field(text(f, 'title'), text(f, 'value')); break;
        case 'ActionSet': this.actions(doc(item)?.actions); break;
        case 'ColumnSet': for (const c of list(doc(item)?.columns)) this.walk(doc(c)?.items); break;
        case 'Table':
          for (const row of list(doc(item)?.rows)) for (const c of list(doc(row)?.cells)) this.walk(doc(c)?.items);
          break;
        default: this.walk(doc(item)?.items);
      }
    }
  }

  actions(actions: unknown): void {
    for (const action of list(actions)) {
      const title = text(action, 'title');
      if (text(action, 'type') === 'Action.OpenUrl') this.addLink(title, text(action, 'url'));
      else if (title) this.buttons.push(title);
    }
  }

  /** An image ahead of the card's first words: its logo, shown beside the title. */
  setIcon(url: string | null): void {
    if (url && this.icon === null && this.title === null && this.lines.length === 0 && /^https?:\/\//.test(url)) this.icon = url;
  }

  hero(card: unknown): void {
    this.setIcon(list(doc(card)?.images).map((i) => text(i, 'url')).find((u) => u !== null) ?? null);
    this.words(card);
    this.tapButtons(card);
  }

  private words(card: unknown): void {
    this.title = this.heading(card);
    this.line(text(card, 'subtitle'), false);
    this.line(text(card, 'text'), false);
  }

  private heading(card: unknown): string | null {
    const title = text(card, 'title');
    return title === null ? null : named(title);
  }

  private tapButtons(card: unknown): void {
    for (const button of list(doc(card)?.buttons)) {
      const title = text(button, 'title');
      if (text(button, 'type') === 'openUrl') this.addLink(title, text(button, 'value'));
      else if (title) this.buttons.push(title);
    }
  }

  /** A list, a receipt, a sign-in or an unknown card: its words, its rows
   *  (`items`, each with the page it opens) and its links. */
  any(card: unknown): void {
    this.words(card);
    for (const f of list(doc(card)?.facts)) this.field(text(f, 'key') ?? text(f, 'title'), text(f, 'value'));
    for (const item of list(doc(card)?.items)) {
      const title = this.heading(item);
      const row = [title === null ? null : link(title, text(doc(item)?.tap, 'value')) ?? title, ...['subtitle', 'text', 'price'].map((key) => text(item, key))];
      this.line(row.filter((part) => part !== null).join(' - ') || null, false);
    }
    const total = text(card, 'total');
    if (total !== null) this.field('Total', total);
    this.actions(doc(card)?.actions);
    this.tapButtons(card);
  }

  connector(card: unknown): void {
    this.setIcon(list(doc(card)?.sections).map((s) => text(s, 'activityImage')).find((u) => u !== null) ?? null);
    this.title = this.heading(card);
    this.line(text(card, 'text'), false);
    const theme = (text(card, 'themeColor') ?? '').replace(/^#/, '');
    this.color = /^[0-9a-fA-F]{6}$/.test(theme) ? `#${theme.toLowerCase()}` : null;
    for (const section of list(doc(card)?.sections)) {
      for (const key of ['activityTitle', 'activitySubtitle', 'activityText', 'title', 'text']) this.line(text(section, key), false);
      for (const f of list(doc(section)?.facts)) this.field(text(f, 'name'), text(f, 'value'));
      this.openUri(doc(section)?.potentialAction);
    }
    this.openUri(doc(card)?.potentialAction);
    if (this.isEmpty()) this.line(text(card, 'summary'), false);
  }

  openUri(actions: unknown): void {
    for (const action of list(actions)) {
      const name = text(action, 'name');
      if (text(action, '@type') !== 'OpenUri') {
        if (name) this.buttons.push(name);
        continue;
      }
      const target = list(doc(action)?.targets).find((t) => { const os = text(t, 'os'); return os === null || os === 'default'; });
      this.addLink(name, text(target, 'uri'));
    }
  }

  finish(): Doc {
    if (this.isEmpty()) {
      this.title = UNNAMED;
      this.lines = this.buttons;
    }
    let body = this.lines.join('\n\n');
    if (this.links.length > 0) body += (body === '' ? '' : '\n\n') + this.links.join(' · ');
    const out: Doc = {};
    if (this.title) out.title = this.title;
    if (body !== '') out.text = body;
    if (this.fields.length > 0) out.fields = this.fields;
    if (this.icon) out.thumb_url = this.icon;
    if (this.color) out.color = this.color;
    return out;
  }
}
