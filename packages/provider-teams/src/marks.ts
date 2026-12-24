/**
 * Emphasis, quotes and blank lines of the markdown Teams' HTML becomes. The
 * converter writes them, and the characters of the text that markdown would
 * read as syntax, as noncharacters (U+FDD0 to U+FDEF, which no text may hold);
 * `settle` then writes the markdown both readers, the desktop's `parse` and
 * `@rocket.chat/message-parser`, show as Teams does. Mirrors
 * `crates/rv-teams/src/marks.rs`.
 */

export const BOLD = 0, ITALIC = 1, STRIKE = 2, CODE = 3;
type Kind = 0 | 1 | 2 | 3;

const KINDS: readonly Kind[] = [BOLD, ITALIC, STRIKE, CODE];
const MARKS = [['\ufdd0', '\ufdd1', '**'], ['\ufdd2', '\ufdd3', '_'], ['\ufdd4', '\ufdd5', '~~'], ['\ufdd6', '\ufdd7', '`']] as const;

/** The characters a backslash keeps as text in both readers, and the backslash. */
const LITERALS = '*_~`#.\\';
const FIRST_LITERAL = 0xfdd8;

/** A code block's fence, alone on its line. */
export const FENCE = '\ufddf';
/** A blank line the author put there, alone on its line. */
export const BLANK = '\ufde0';
export const QUOTE_ON = '\ufde1';
export const QUOTE_OFF = '\ufde2';

const RESERVED = /[\ufdd0-\ufdef]/g;
const LITERAL = /[\ufdd8-\ufdde]/g;

const literal = (c: string | undefined): string | null => (c === undefined ? null : LITERALS[c.charCodeAt(0) - FIRST_LITERAL] ?? null);
const guarded = (c: string) => String.fromCharCode(FIRST_LITERAL + LITERALS.indexOf(c));

export function mark(kind: Kind, closing: boolean): string {
  return MARKS[kind][closing ? 1 : 0];
}

/** `text` as words of a message: what markdown would read as syntax set apart. */
export function guard(text: string): string {
  return verbatim(text).replace(/[*_~`#.\\]/g, guarded);
}

/** `text` kept as it is, for a code block. */
export function verbatim(text: string): string {
  return text.replace(RESERVED, '');
}

/** The words alone, without emphasis. */
export function plain(text: string): string {
  return text.replace(LITERAL, (c) => literal(c) ?? '').replace(RESERVED, '');
}

/** The last character shown so far. */
export function lastShown(text: string): string {
  for (let end = text.length; end > 0; end -= 1) {
    const c = plain(text[end - 1]!);
    if (c !== '') return c;
  }
  return '';
}

/** Whether nothing is written yet on the current line past `from`, where its
 *  list or heading marker ends. */
export function freshLine(text: string, from: number): boolean {
  return plain(text.slice(Math.max(text.lastIndexOf('\n') + 1, from))).trim() === '';
}

/** Markdown whose backslash escapes stand as the characters they keep: what a
 *  person reads, code apart. */
export function unescapeMarkdown(text: string): string {
  return plain(protect(text));
}

/** `text` with the characters its backslashes keep as text set apart, code
 *  aside; `plain` gives them back. */
export function protect(text: string): string {
  let fenced = false;
  return text.split('\n').map((line) => {
    const fence = line.trimStart().startsWith('```');
    if (fence) fenced = !fenced;
    if (fence || fenced) return line;
    return line.replace(/\\([*_~`#.])|`[^`]+`/g, (whole, kept?: string) => (kept === undefined ? whole : guarded(kept)));
  }).join('\n');
}

type On = readonly [boolean, boolean, boolean, boolean];
type Cell = { c: string; on: [boolean, boolean, boolean, boolean] };
type Line = { depth: number; text: string | null; blank: boolean };

const NONE: On = [false, false, false, false];
const isSpace = (c: string) => /^\s$/u.test(c);
const isWord = (c: string | null) => c !== null && /^[\p{L}\p{N}]$/u.test(c);

/** The markdown of what the converter wrote. */
export function settle(text: string): string {
  const lines: Line[] = [];
  const open = [0, 0, 0, 0];
  const state = (): Cell['on'] => [open[0]! > 0, open[1]! > 0, open[2]! > 0, open[3]! > 0];
  let depth = 0;
  let fenced = false;
  for (const raw of text.split('\n')) {
    if (raw.includes(FENCE)) {
      fenced = !fenced;
      lines.push({ depth, text: '```', blank: false });
      continue;
    }
    if (fenced) {
      lines.push({ depth, text: raw.replace(/\r+$/, ''), blank: false });
      continue;
    }
    const cells: Cell[] = [];
    let inCode: On | null = null;
    let blank = false;
    for (const c of raw) {
      const kind = MARKS.findIndex(([on, off]) => c === on || c === off);
      if (kind >= 0) {
        open[kind] = Math.max(0, open[kind]! + (c === MARKS[kind]![0] ? 1 : -1));
        inCode = open[CODE]! > 0 ? inCode ?? state() : null;
      } else if (c === QUOTE_ON) depth += 1;
      else if (c === QUOTE_OFF) depth = Math.max(0, depth - 1);
      else if (c === BLANK) blank = true;
      else cells.push({ c, on: inCode === null ? state() : [inCode[0], inCode[1], inCode[2], inCode[3]] });
    }
    while (cells.length > 0 && isSpace(cells[cells.length - 1]!.c)) cells.pop();
    lines.push({ depth, text: cells.length === 0 ? null : write(cells), blank });
  }
  return join(lines);
}

/** The lines together: the blank lines layout left are one at most, those the
 *  author put there all stay, and a quote neither starts nor ends on one. */
function join(lines: Line[]): string {
  const out: string[] = [];
  const prefix = (depth: number, line: string) => ('> '.repeat(depth) + line).trimEnd();
  let last: number | null = null;
  let soft = false, kept = 0, shallow = Infinity;
  for (const { depth, text, blank } of lines) {
    if (text === null) {
      if (blank) kept += 1;
      else soft = true;
      shallow = Math.min(shallow, depth);
      continue;
    }
    if (last !== null) {
      const line = prefix(Math.min(shallow, depth, last), '');
      for (let n = kept > 0 ? kept : soft ? 1 : 0; n > 0; n -= 1) out.push(line);
    }
    out.push(depth === 0 ? text : prefix(depth, text));
    last = depth;
    soft = false;
    kept = 0;
    shallow = Infinity;
  }
  return out.join('\n');
}

/** One line's text with its emphasis: each mark hugs its words and is dropped
 *  where the readers would show it raw (inside a word, around what it would
 *  itself be read from), and a character of the text is escaped only where they
 *  would take it for syntax. */
function write(cells: Cell[]): string {
  const marker = /^\s*(?:(#+) |- |\d+\. )?/.exec(cells.map(({ c }) => c).join(''));
  const start = [...(marker?.[0] ?? '')].length;
  const heading = marker?.[1] !== undefined;
  cells.forEach((cell, i) => { if (heading || i < start) cell.on = [...NONE]; });
  const shown = (i: number): string | null => { const c = cells[i]?.c; return c === undefined ? null : literal(c) ?? c; };
  shrink(cells, CODE, (from, to) => !cells.slice(from, to).some(({ c }) => literal(c) === '`'));
  const escapes = heading ? cells.map(() => false) : escaped(cells, start);
  for (const kind of [BOLD, ITALIC, STRIKE] as const) {
    shrink(cells, kind, (from, to) => {
      for (let i = from; i < to; i += 1) {
        if (!cells[i]!.on[CODE] && (escapes[i] || literal(cells[i]!.c) === MARKS[kind][2][0])) return false;
      }
      if (kind !== ITALIC) return true;
      let lastWord = to - 1;
      while (lastWord > from && !isSpace(cells[lastWord - 1]!.c)) lastWord -= 1;
      const after = shown(to);
      return !isWord(shown(from - 1)) && !isWord(after) && after !== '@' && shown(lastWord) !== '@';
    });
  }
  let out = '';
  const open: Kind[] = [];
  for (let i = 0; i <= cells.length; i += 1) {
    const on = cells[i]?.on ?? NONE;
    while (open.some((kind) => !on[kind])) out += MARKS[open.pop()!][2];
    const cell = cells[i];
    if (!cell) break;
    const run = (kind: Kind) => { let n = i; while (cells[n]?.on[kind]) n += 1; return n; };
    for (const kind of KINDS.filter((k) => on[k] && !open.includes(k) && !isSpace(cell.c)).sort((a, b) => run(b) - run(a))) {
      out += MARKS[kind][2];
      open.push(kind);
    }
    if (escapes[i] && !on[CODE]) out += '\\';
    out += literal(cell.c) ?? cell.c;
  }
  return out;
}

/** Tightens each run of `kind` to its words, and drops the runs without any or
 *  that `keeps` refuses. */
function shrink(cells: Cell[], kind: Kind, keeps: (from: number, to: number) => boolean): void {
  for (let at = 0; at < cells.length;) {
    if (!cells[at]!.on[kind]) { at += 1; continue; }
    let end = at;
    while (cells[end]?.on[kind]) end += 1;
    let from = at, to = end;
    while (from < end && isSpace(cells[from]!.c)) from += 1;
    while (to > from && isSpace(cells[to - 1]!.c)) to -= 1;
    const kept = from < to && keeps(from, to);
    for (let i = at; i < end; i += 1) cells[i]!.on[kind] = kept && i >= from && i < to;
    at = end;
  }
}

/** The characters of the line that would be read as syntax. */
function escaped(cells: Cell[], start: number): boolean[] {
  const text = (i: number): string | null => { const cell = cells[i]; return cell && !cell.on[CODE] ? literal(cell.c) : null; };
  const shown = (i: number): string | null => { const c = cells[i]?.c; return c === undefined ? null : literal(c) ?? c; };
  const solid = (c: string | null) => c !== null && !isSpace(c);
  const inLink: boolean[] = [];
  let word = '';
  for (let i = 0; i < cells.length; i += 1) {
    const c = shown(i)!;
    if (isSpace(c)) word = '';
    else word += c;
    inLink.push(word.includes('://'));
  }
  const all = cells.map((_, i) => i);
  const many = (c: string, kind: Kind) => all.filter((i) => text(i) === c).length > 1 || cells.some(({ on }) => on[kind]);
  const stars = many('*', BOLD), waves = many('~', STRIKE), ticks = many('`', CODE);
  const opener = all.findIndex((i) => text(i) === '_' && !isWord(shown(i - 1)) && solid(shown(i + 1)));
  const closer = all.findLastIndex((i) => text(i) === '_' && !isWord(shown(i + 1)) && solid(shown(i - 1)));
  const slants = cells.some(({ on }) => on[ITALIC]) || (opener >= 0 && opener < closer);
  const run = (test: (i: number) => boolean) => { let n = start; while (n < cells.length && test(n)) n += 1; return n - start; };
  const hashes = run((i) => text(i) === '#');
  const digits = run((i) => /^\d$/.test(shown(i) ?? ''));
  return all.map((i) => {
    const c = text(i);
    if (c === null || inLink[i]) return false;
    if (c !== '\\' && text(i - 1) === '\\') return true;
    switch (c) {
      case '*': return stars || (i === start && shown(i + 1) === ' ');
      case '~': return waves;
      case '`': return ticks;
      case '_': return slants && !(isWord(shown(i - 1)) && isWord(shown(i + 1)));
      case '#': return i === start && hashes <= 6 && shown(start + hashes) === ' ';
      case '.': return digits > 0 && i === start + digits && shown(i + 1) === ' ';
      default: return false;
    }
  });
}
