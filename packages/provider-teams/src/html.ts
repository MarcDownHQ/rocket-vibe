/**
 * Reading Teams' HTML by its tags: where one ends, its attributes, the element
 * it opens and the blocks a message is made of. Mirrors
 * `crates/rv-teams/src/html.rs`.
 */

/** Where the tag starting at `from` closes (its `>`): one inside a quoted
 *  attribute value does not count. */
export function tagEnd(html: string, from = 0): number {
  let quote: string | null = null;
  let assigned = false;
  for (let at = from; at < html.length; at += 1) {
    const c = html[at]!;
    if (quote !== null) {
      if (c === quote) quote = null;
    } else if ((c === '"' || c === "'") && assigned) quote = c;
    else if (c === '>') return at;
    if (quote === null && !/\s/.test(c)) assigned = c === '=';
  }
  return html.indexOf('>', from);
}

const ATTRIBUTE = /([^\s=>/][^\s=>]*|=)(?:\s*=\s*(?:"([^"]*)"?|'([^']*)'?|([^\s>]*)))?/g;

/** The attributes of a tag, by lower-case name. */
export function attributes(tag: string): [string, string][] {
  const body = tag.replace(/^[</]*[^\s/>]*/, '');
  return Array.from(body.matchAll(ATTRIBUTE), (m) => [m[1]!, m[2] ?? m[3] ?? m[4] ?? '']);
}

export function attribute(tag: string, name: string): string | null {
  return attributes(tag).find(([known]) => known.toLowerCase() === name.toLowerCase())?.[1] ?? null;
}

/** Whether a tag's `itemtype` is one of Skype's schema, `Mention` or `Reply`. */
export function isItem(tag: string, kind: string): boolean {
  return attribute(tag, 'itemtype')?.endsWith(`/${kind}`) ?? false;
}

export function tagName(tag: string): string {
  return (/^[</]*([a-z0-9]*)/i.exec(tag)?.[1] ?? '').toLowerCase();
}

const VOID: ReadonlySet<string> = new Set(['br', 'hr', 'img', 'input', 'meta', 'link', 'source']);

/** A tag an HTML text holds (`text` between its `<` and `>`), with where it starts and ends. */
export type Tag = { name: string; closing: boolean; text: string; start: number; end: number };

/** The next tag of `html` from `from`, comments aside. */
export function nextTag(html: string, from: number): Tag | null {
  for (let at = from; ;) {
    const start = html.indexOf('<', at);
    if (start < 0) return null;
    if (html.startsWith('<!--', start)) {
      const end = html.indexOf('-->', start);
      if (end < 0) return null;
      at = end + 3;
      continue;
    }
    const end = tagEnd(html, start);
    if (end < 0) return null;
    const text = html.slice(start + 1, end);
    return { name: tagName(text), closing: text.startsWith('/'), text, start, end: end + 1 };
  }
}

/** Every tag of `html`, in order. */
export function tags(html: string): Tag[] {
  const out: Tag[] = [];
  for (let tag = nextTag(html, 0); tag !== null; tag = nextTag(html, tag.end)) out.push(tag);
  return out;
}

/** Where the content of the element opened by `open` ends and where the
 *  element itself does; an unclosed one runs to the end. */
export function elementEnd(html: string, open: Tag): [number, number] {
  if (VOID.has(open.name) || open.text.endsWith('/')) return [open.end, open.end];
  let depth = 1;
  for (let tag = nextTag(html, open.end); tag !== null; tag = nextTag(html, tag.end)) {
    if (tag.name !== open.name || (tag.text.endsWith('/') && !tag.closing)) continue;
    depth += tag.closing ? -1 : 1;
    if (depth === 0) return [tag.start, tag.end];
  }
  return [html.length, html.length];
}

/** The elements of `html` that `wanted` picks, whole, the outermost only. */
export function elements(html: string, wanted: (tag: Tag) => boolean): { tag: Tag; html: string }[] {
  const out: { tag: Tag; html: string }[] = [];
  for (let tag = nextTag(html, 0); tag !== null;) {
    let from = tag.end;
    if (!tag.closing && wanted(tag)) {
      from = elementEnd(html, tag)[1];
      out.push({ tag, html: html.slice(tag.start, from) });
    }
    tag = nextTag(html, from);
  }
  return out;
}

/** `html` cut into its outermost elements and the text between them. */
export function blocks(html: string): string[] {
  const out: string[] = [];
  let from = 0;
  for (let tag = nextTag(html, 0); tag !== null; tag = nextTag(html, from)) {
    if (tag.start > from) out.push(html.slice(from, tag.start));
    from = tag.closing ? tag.end : elementEnd(html, tag)[1];
    out.push(html.slice(tag.start, from));
  }
  if (from < html.length) out.push(html.slice(from));
  return out;
}

/** `html` without the elements `gone` picks by their tag. */
export function withoutElements(html: string, gone: (tag: string) => boolean): string {
  let out = '';
  let from = 0;
  for (let tag = nextTag(html, 0); tag !== null; tag = nextTag(html, from)) {
    const picked = !tag.closing && gone(tag.text);
    out += html.slice(from, picked ? tag.start : tag.end);
    from = picked ? elementEnd(html, tag)[1] : tag.end;
  }
  return out + html.slice(from);
}
