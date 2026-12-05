/**
 * "Export chat": a room's whole history written in WhatsApp's Android export
 * format, the same bytes as the WhatsApp engine's (crates/rv-whatsapp/engine
 * `export.rs`, its golden vector) and the desktop's. Pure: the pages, the
 * names and the file system are handed in.
 */

import type { HistoryMessage, HistoryPage, RoomFile } from './provider.ts';
import { attachmentFile } from './roomFiles.ts';
import { callSummaryText, systemPreview, systemText } from './systemMessages.ts';
import type { TranslateFn } from '../ui/messages.ts';

export type ExportKind = 'image' | 'video' | 'gif' | 'audio' | 'voice' | 'sticker' | 'document';

export type ExportAttachment = { kind: ExportKind; mime: string; fileName: string; caption: string; file: RoomFile | null };

/** One message as the export writes it; `system` is its sentence, `standalone` when it names nobody. */
export type ExportEntry = {
  id: string;
  ts: number;
  author: string;
  text: string;
  attachments: ExportAttachment[];
  deleted: boolean;
  system: string | null;
  standalone: boolean;
};

export const DELETED_TEXT = 'This message was deleted';
export const MEDIA_OMITTED = '<Media omitted>';
export const ENCRYPTED_TEXT = '<Encrypted message>';

/** Minutes east of UTC at `ts`, the device's own by default. */
export type ZoneOffset = (ts: number) => number;
const deviceOffset: ZoneOffset = (ts) => -new Date(ts).getTimezoneOffset();

const pad = (n: number, width = 2) => String(n).padStart(width, '0');

function shifted(ts: number, offset: ZoneOffset): Date {
  return new Date(ts + offset(ts) * 60_000);
}

/** `DD/MM/YYYY, HH:MM`. */
export function stamp(ts: number, offset: ZoneOffset = deviceOffset): string {
  const d = shifted(ts, offset);
  return `${pad(d.getUTCDate())}/${pad(d.getUTCMonth() + 1)}/${pad(d.getUTCFullYear(), 4)}, ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`;
}

/** `YYYYMMDD`, the day in a media file's name. */
export function localDay(ts: number, offset: ZoneOffset = deviceOffset): string {
  const d = shifted(ts, offset);
  return `${pad(d.getUTCFullYear(), 4)}${pad(d.getUTCMonth() + 1)}${pad(d.getUTCDate())}`;
}

function lines(text: string): string {
  return text.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
}

/**
 * One message's lines, the last one ended; null for what is not shown.
 * `files[i]` names attachment `i` in the archive, null when it is not there.
 */
export function render(entry: ExportEntry, when: string, files: readonly (string | null)[] = []): string | null {
  if (entry.deleted) return `${when} - ${entry.author}: ${DELETED_TEXT}\n`;
  if (entry.system !== null) {
    return entry.standalone || entry.author === '' ? `${when} - ${lines(entry.system)}\n` : `${when} - ${entry.author} ${lines(entry.system)}\n`;
  }
  if (entry.attachments.length === 0) {
    return entry.text === '' ? null : `${when} - ${entry.author}: ${lines(entry.text)}\n`;
  }
  return entry.attachments
    .map((attachment, i) => {
      const file = files[i] ?? null;
      const shown = file !== null ? `${file} (file attached)` : MEDIA_OMITTED;
      const captions = [i === 0 ? entry.text : '', attachment.caption].filter((c, at, all) => c !== '' && all.indexOf(c) === at);
      const body = [shown, ...captions].join('\n');
      return `${when} - ${entry.author}: ${lines(body)}\n`;
    })
    .join('');
}

const FORBIDDEN = new Set(['/', '\\', ':', '*', '?', '"', '<', '>', '|']);
const WHITE_SPACE = /[\t-\r \u0085\u00A0\u1680\u2000-\u200A\u2028\u2029\u202F\u205F\u3000]/u;
const isControl = (c: string) => {
  const code = c.codePointAt(0) ?? 0;
  return code <= 0x1f || (code >= 0x7f && code <= 0x9f);
};

/** A name every file system the export lands on accepts. */
export function safeName(name: string): string {
  const chars = Array.from(name, (c) => (isControl(c) || FORBIDDEN.has(c) ? '_' : c)).slice(0, 120);
  let start = 0;
  let end = chars.length;
  const trimmed = (c: string) => c === '.' || WHITE_SPACE.test(c);
  while (start < end && trimmed(chars[start]!)) start++;
  while (end > start && trimmed(chars[end - 1]!)) end--;
  const out = chars.slice(start, end).join('');
  return out === '' ? 'chat' : out;
}

const MIME_EXTENSIONS: Record<string, string> = {
  'image/jpeg': '.jpg',
  'image/png': '.png',
  'image/webp': '.webp',
  'image/gif': '.gif',
  'video/mp4': '.mp4',
  'audio/ogg': '.ogg',
  'audio/mpeg': '.mp3',
  'audio/mp4': '.m4a',
  'application/pdf': '.pdf',
  'text/plain': '.txt',
  'application/zip': '.zip',
};

/** An attachment's extension, dot included: from its name, else its type, else its kind. */
export function mediaExtension(kind: string, mime: string, name: string): string {
  const base = name.split('/').at(-1) ?? '';
  const dot = base.lastIndexOf('.');
  const ext = dot > 0 ? base.slice(dot + 1) : '';
  if (ext !== '' && new TextEncoder().encode(ext).length < 8) return `.${ext}`;
  const fromMime = MIME_EXTENSIONS[(mime.split(';')[0] ?? '').trim()];
  if (fromMime !== undefined) return fromMime;
  switch (kind) {
    case 'image': return '.jpg';
    case 'video':
    case 'gif': return '.mp4';
    case 'voice':
    case 'audio': return '.ogg';
    case 'sticker': return '.webp';
    default: return '';
  }
}

const PREFIXES: Partial<Record<string, string>> = { image: 'IMG', video: 'VID', gif: 'VID', audio: 'AUD', voice: 'PTT', sticker: 'STK' };

/** Media file names within one archive: `<KIND>-<day>-WA<NNNN>`, a document under its own name, each name once. */
export class MediaNames {
  private counter = 0;
  private readonly used = new Set<string>();
  private lastCounted = false;

  next(kind: string, mime: string, fileName: string, day: string): string {
    const ext = mediaExtension(kind, mime, fileName);
    const named = kind === 'document' && fileName !== '';
    let name: string;
    if (named) {
      name = safeName(fileName);
    } else {
      this.counter += 1;
      name = `${PREFIXES[kind] ?? 'DOC'}-${day}-WA${pad(this.counter, 4)}${ext}`;
    }
    this.lastCounted = !named;
    const dot = name.lastIndexOf('.');
    const [stem, tail] = dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ''];
    let unique = name;
    for (let n = 2; this.used.has(unique); n++) unique = `${stem} (${n})${tail}`;
    this.used.add(unique);
    return unique;
  }

  /** Gives back the last name, its attachment not written. */
  undo(name: string): void {
    this.used.delete(name);
    if (this.lastCounted) {
      this.counter -= 1;
      this.lastCounted = false;
    }
  }
}

/** `WhatsApp Chat with <room>.txt` or `.zip`, the room's name made safe. */
export function exportFileName(room: string, zip: boolean): string {
  return `WhatsApp Chat with ${safeName(room)}.${zip ? 'zip' : 'txt'}`;
}

/** The same file named as partial: ` (partial)` before its extension. */
export function partialPath(path: string): string {
  const slash = path.lastIndexOf('/');
  const dot = path.lastIndexOf('.');
  return dot > slash + 1 ? `${path.slice(0, dot)} (partial)${path.slice(dot)}` : `${path} (partial)`;
}

function kindOf(file: RoomFile): ExportKind {
  return file.kind === 'file' ? 'document' : file.kind;
}

function parsedAttachments(raw: string | null): Record<string, unknown>[] {
  if (raw === null) return [];
  try {
    const list = JSON.parse(raw) as unknown;
    return Array.isArray(list) ? list.filter((a): a is Record<string, unknown> => typeof a === 'object' && a !== null && !Array.isArray(a)) : [];
  } catch {
    return [];
  }
}

const CALL_TYPES = (type: string) => type === 'videoconf' || type === 'videoconf-ended' || type.startsWith('rv-call');

export type EntryContext = {
  t: TranslateFn;
  /** The author as the timeline shows them. */
  author(message: HistoryMessage): string;
  /** An encrypted message's plaintext, null when it cannot be read. */
  decrypt?(message: HistoryMessage): { text: string; attachments: string | null } | null;
};

/** A history message as the export writes it. */
export function exportEntry(message: HistoryMessage, ctx: EntryContext): ExportEntry {
  const author = ctx.author(message);
  const base = { id: message.id, ts: message.ts, author, text: '', attachments: [], deleted: false, system: null, standalone: false };
  if (message.deleted === true || message.systemType === 'rm') return { ...base, deleted: true };
  let text = message.text ?? '';
  let attachments = message.attachments;
  const type = message.systemType;
  if (type === 'e2e') {
    const plain = message.text !== null ? { text: message.text, attachments: message.attachments } : (ctx.decrypt?.(message) ?? null);
    if (plain === null) return { ...base, text: ENCRYPTED_TEXT };
    text = plain.text;
    attachments = plain.attachments;
  } else if (type !== null) {
    if (CALL_TYPES(type)) {
      const sentence = type === 'videoconf-ended' ? callSummaryText(ctx.t, 'rv-call-answered', text) : systemPreview(ctx.t, type, text);
      return { ...base, system: sentence ?? '', standalone: true };
    }
    return { ...base, system: systemText(ctx.t, type, message.text) };
  }
  const files = parsedAttachments(attachments).flatMap((a): ExportAttachment[] => {
    const file = attachmentFile(a, { id: message.id, ts: message.ts, author });
    if (file === null) return [];
    const caption = typeof a.description === 'string' ? a.description : '';
    return [{ kind: kindOf(file), mime: file.mime, fileName: file.name, caption, file }];
  });
  return { ...base, text, attachments: files };
}

/** Oldest first; two messages of one millisecond by id. */
export function chronological(entries: Iterable<ExportEntry>): ExportEntry[] {
  return [...entries].sort((a, b) => a.ts - b.ts || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
}

/** The whole text, without media: what the `.txt` holds. */
export function exportText(entries: Iterable<ExportEntry>, offset: ZoneOffset = deviceOffset): string {
  return chronological(entries).map((e) => render(e, stamp(e.ts, offset)) ?? '').join('');
}

/** Why a history read stopped short. */
export type HistoryStop = 'refused' | 'unreachable' | 'history_unavailable' | 'cancelled';

export type CollectProgress = { messages: number; oldestTs: number; waiting: boolean };

export type CollectOptions = {
  onPage(messages: readonly HistoryMessage[]): void;
  onProgress(progress: CollectProgress): void;
  cancelled(): boolean;
  sleep(ms: number): Promise<void>;
};

/** How long to wait before asking again; null when the error is not worth waiting for. */
export function retryDelay(error: unknown, failures: number, limits: number): { wait: number; rateLimited: boolean } | null {
  const e = error as { status?: unknown; code?: unknown; retryAfter?: unknown } | null;
  const status = typeof e?.status === 'number' ? e.status : null;
  if (status === 429 || e?.code === 'ratelimited') {
    const after = typeof e?.retryAfter === 'number' && e.retryAfter > 0 ? e.retryAfter * 1000 : 0;
    return { wait: Math.max(after, Math.min(60_000, 15_000 * 2 ** Math.min(limits, 2))), rateLimited: true };
  }
  if (status !== null && status >= 400 && status < 500) return null;
  return failures < NETWORK_TRIES ? { wait: 5_000 * 3 ** failures, rateLimited: false } : null;
}

const NETWORK_TRIES = 3;

/**
 * Reads every page from the newest back to the room's first message.
 * A rate limit is waited out however long it lasts; a refusal or a server
 * that stays unreachable ends the read short, with what came so far.
 */
export async function collectHistory(
  page: (cursor: string | null) => Promise<HistoryPage>,
  options: CollectOptions,
): Promise<{ complete: true } | { complete: false; reason: HistoryStop }> {
  const seen = new Set<string>();
  const cursors = new Set<string>();
  let oldestTs = 0;
  let cursor: string | null = null;
  let failures = 0;
  let limits = 0;
  const wait = async (ms: number) => {
    for (let left = ms; left > 0 && !options.cancelled(); left -= 1_000) await options.sleep(Math.min(1_000, left));
  };
  for (;;) {
    if (options.cancelled()) return { complete: false, reason: 'cancelled' };
    let result: HistoryPage;
    try {
      result = await page(cursor);
    } catch (error) {
      if (options.cancelled()) return { complete: false, reason: 'cancelled' };
      const retry = retryDelay(error, failures, limits);
      if (retry === null) {
        const status = (error as { status?: unknown } | null)?.status;
        return { complete: false, reason: typeof status === 'number' && status >= 400 && status < 500 ? 'refused' : 'unreachable' };
      }
      if (retry.rateLimited) limits += 1;
      else failures += 1;
      options.onProgress({ messages: seen.size, oldestTs, waiting: true });
      await wait(retry.wait);
      continue;
    }
    failures = 0;
    limits = 0;
    const fresh = result.messages.filter((m) => !seen.has(m.id));
    for (const m of fresh) {
      seen.add(m.id);
      if (m.ts > 0 && (oldestTs === 0 || m.ts < oldestTs)) oldestTs = m.ts;
    }
    if (fresh.length > 0) options.onPage(fresh);
    options.onProgress({ messages: seen.size, oldestTs, waiting: false });
    if (result.next === null) return { complete: true };
    if (cursors.has(result.next)) return { complete: false, reason: 'history_unavailable' };
    cursors.add(result.next);
    cursor = result.next;
  }
}
