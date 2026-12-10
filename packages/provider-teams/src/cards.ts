/**
 * Bot cards: a `RichText/Media_Card` message (Workflows, connectors, bots)
 * carries its Bot Framework activity base64 in `<Swift b64="…">`. Its Adaptive,
 * hero, thumbnail and Office 365 connector cards become the Rocket.Chat card
 * attachments the apps draw: a title, markdown text, fields, links, a color.
 * Mirrors `rv-teams/src/cards.rs`.
 */

export const CARD_KIND = 'RichText/Media_Card';

type Doc = Record<string, unknown>;
type Field = { title: string; value: string; short: false };

const doc = (v: unknown): Doc | null => (v !== null && typeof v === 'object' && !Array.isArray(v) ? (v as Doc) : null);
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const text = (v: unknown, key: string): string | null => {
  const value = doc(v)?.[key];
  return typeof value === 'string' && value.trim() !== '' ? value.trim() : null;
};

/** The card attachments a `RichText/Media_Card` message's content carries. */
export function cardAttachments(content: string): Doc[] {
  const out: Doc[] = [];
  for (const a of list(doc(activity(content))?.attachments)) {
    const body = doc(a)?.content;
    if (!doc(body)) continue;
    const card = new Card();
    switch (text(a, 'contentType')) {
      case 'application/vnd.microsoft.card.adaptive':
        card.walk(doc(body)?.body);
        card.actions(doc(body)?.actions);
        break;
      case 'application/vnd.microsoft.card.hero':
      case 'application/vnd.microsoft.card.thumbnail':
        card.hero(body);
        break;
      case 'application/vnd.microsoft.teams.card.o365connector':
        card.connector(body);
        break;
      default:
        continue;
    }
    const finished = card.finish();
    if (finished) out.push(finished);
  }
  return out;
}

function activity(content: string): unknown {
  const match = /b64="([^"]*)"/.exec(content);
  if (!match) return null;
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
  color: string | null = null;
  icon: string | null = null;

  line(line: string | null, isHeading: boolean): void {
    if (!line) return;
    if (isHeading && this.title === null && this.lines.length === 0) {
      this.title = (/^\*\*([\s\S]*)\*\*$/.exec(line)?.[1] ?? line).trim();
    } else this.lines.push(line);
  }

  field(title: string | null, value: string | null): void {
    if (title) this.fields.push({ title, value: value ?? '', short: false });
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
      const l = text(action, 'type') === 'Action.OpenUrl' ? link(text(action, 'title'), text(action, 'url')) : null;
      if (l) this.links.push(l);
    }
  }

  /** An image ahead of the card's first words: its logo, shown beside the title. */
  setIcon(url: string | null): void {
    if (url && this.icon === null && this.title === null && this.lines.length === 0 && /^https?:\/\//.test(url)) this.icon = url;
  }

  hero(card: unknown): void {
    this.setIcon(list(doc(card)?.images).map((i) => text(i, 'url')).find((u) => u !== null) ?? null);
    this.title = text(card, 'title');
    this.line(text(card, 'subtitle'), false);
    this.line(text(card, 'text'), false);
    for (const button of list(doc(card)?.buttons)) {
      const l = text(button, 'type') === 'openUrl' ? link(text(button, 'title'), text(button, 'value')) : null;
      if (l) this.links.push(l);
    }
  }

  connector(card: unknown): void {
    this.setIcon(list(doc(card)?.sections).map((s) => text(s, 'activityImage')).find((u) => u !== null) ?? null);
    this.title = text(card, 'title');
    this.line(text(card, 'text'), false);
    const theme = (text(card, 'themeColor') ?? '').replace(/^#/, '');
    this.color = /^[0-9a-fA-F]{6}$/.test(theme) ? `#${theme.toLowerCase()}` : null;
    for (const section of list(doc(card)?.sections)) {
      for (const key of ['activityTitle', 'activitySubtitle', 'activityText', 'title', 'text']) this.line(text(section, key), false);
      for (const f of list(doc(section)?.facts)) this.field(text(f, 'name'), text(f, 'value'));
      this.openUri(doc(section)?.potentialAction);
    }
    this.openUri(doc(card)?.potentialAction);
  }

  openUri(actions: unknown): void {
    for (const action of list(actions)) {
      if (text(action, '@type') !== 'OpenUri') continue;
      const target = list(doc(action)?.targets).find((t) => { const os = text(t, 'os'); return os === null || os === 'default'; });
      const l = link(text(action, 'name'), text(target, 'uri'));
      if (l) this.links.push(l);
    }
  }

  finish(): Doc | null {
    let body = this.lines.join('\n\n');
    if (this.links.length > 0) body += (body === '' ? '' : '\n\n') + this.links.join(' · ');
    const out: Doc = {};
    if (this.title) out.title = this.title;
    if (body !== '') out.text = body;
    if (this.fields.length > 0) out.fields = this.fields;
    if (Object.keys(out).length === 0) return null;
    if (this.icon) out.thumb_url = this.icon;
    if (this.color) out.color = this.color;
    return out;
  }
}
