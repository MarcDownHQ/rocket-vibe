import { Buffer } from 'buffer';

export type InlineFileKind = 'video' | 'audio' | 'pdf' | 'text' | 'other';

export const VIDEO_POSTER_MAX_BYTES = 25 * 1024 * 1024;
export const PDF_PREVIEW_MAX_BYTES = 10 * 1024 * 1024;
export const TEXT_PREVIEW_MAX_BYTES = 256 * 1024;

const TEXT_MIMES = new Set([
  'application/json',
  'application/xml',
  'application/x-yaml',
  'application/yaml',
  'application/toml',
  'application/javascript',
  'application/x-javascript',
  'application/x-sh',
  'application/x-shellscript',
  'application/sql',
  'application/x-ndjson',
]);

const VIDEO_EXTENSIONS = new Set(['mp4', 'm4v', 'mov', 'webm', 'mkv', 'ogv', '3gp']);
const AUDIO_EXTENSIONS = new Set(['mp3', 'm4a', 'aac', 'ogg', 'oga', 'opus', 'wav', 'flac', 'weba']);
const TEXT_EXTENSIONS = new Set([
  'txt', 'text', 'md', 'markdown', 'log', 'csv', 'tsv', 'json', 'jsonl', 'ndjson', 'xml', 'yaml', 'yml', 'toml',
  'ini', 'cfg', 'conf', 'properties', 'rs', 'py', 'js', 'mjs', 'cjs', 'ts', 'tsx', 'jsx', 'java', 'kt', 'kts',
  'swift', 'go', 'rb', 'php', 'c', 'h', 'cc', 'cpp', 'hpp', 'cs', 'sh', 'bash', 'zsh', 'sql', 'html', 'htm', 'css',
  'scss', 'diff', 'patch', 'gradle', 'lua', 'pl', 'r', 'dart', 'vue', 'svelte',
]);
function specificMime(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const mime = (value.split(';')[0] ?? '').trim().toLowerCase();
  if (!mime.includes('/') || mime === 'application/octet-stream' || mime === 'binary/octet-stream') return null;
  return mime;
}
export function fileKindOf(mime: string | null | undefined, name: string): InlineFileKind {
  const essence = specificMime(mime);
  if (essence !== null) {
    if (essence.startsWith('video/')) return 'video';
    if (essence.startsWith('audio/')) return 'audio';
    if (essence === 'application/pdf') return 'pdf';
    if (essence.startsWith('text/') || TEXT_MIMES.has(essence)) return 'text';
    return 'other';
  }
  const last = (name.split('/').at(-1) ?? '').split(/[?#]/)[0] ?? '';
  const dot = last.lastIndexOf('.');
  if (dot < 0) return 'other';
  const extension = last.slice(dot + 1).toLowerCase();
  if (VIDEO_EXTENSIONS.has(extension)) return 'video';
  if (AUDIO_EXTENSIONS.has(extension)) return 'audio';
  if (extension === 'pdf') return 'pdf';
  if (TEXT_EXTENSIONS.has(extension)) return 'text';
  return 'other';
}

type Fields = Record<string, unknown>;

const str = (value: unknown): string | null => (typeof value === 'string' && value !== '' ? value : null);
export function attachmentMime(attachment: unknown): string | null {
  if (typeof attachment !== 'object' || attachment === null) return null;
  const a = attachment as Fields;
  const native = typeof a.native_file === 'object' && a.native_file !== null ? (a.native_file as Fields) : null;
  for (const value of [a.mime, a.mime_type, a.file_type, a.format, a.type, a.video_type, a.audio_type, native?.media_type]) {
    const mime = specificMime(value);
    if (mime !== null) return mime;
  }
  return null;
}
export function attachmentKind(attachment: unknown): InlineFileKind {
  if (typeof attachment !== 'object' || attachment === null) return 'other';
  const a = attachment as Fields;
  if (typeof a.audio_url === 'string') return 'audio';
  if (typeof a.video_url === 'string') return 'video';
  const title = str(a.title);
  const name = title !== null && title.includes('.') ? title : (str(a.title_link) ?? title ?? '');
  return fileKindOf(attachmentMime(a), name);
}
export function previewsUnasked(kind: InlineFileKind, size: number | null | undefined): boolean {
  const cap =
    kind === 'video' ? VIDEO_POSTER_MAX_BYTES
    : kind === 'pdf' ? PDF_PREVIEW_MAX_BYTES
    : kind === 'text' ? TEXT_PREVIEW_MAX_BYTES
    : 0;
  return typeof size === 'number' && Number.isFinite(size) && size > 0 && size <= cap;
}

export const TEXT_PREVIEW_LINES = 8;
export const TEXT_EXPANDED_LINES = 200;
const TEXT_LINE_CHARS = 1000;
const BINARY_PROBE_BYTES = 8 * 1024;

export type TextPreview = {
  lines: string[];
  more: boolean;
};

function clipLine(line: string): string {
  if (line.length <= TEXT_LINE_CHARS) return line;
  const chars = Array.from(line);
  return chars.length > TEXT_LINE_CHARS ? `${chars.slice(0, TEXT_LINE_CHARS).join('')}…` : line;
}
export function textPreview(bytes: Uint8Array): TextPreview | null {
  const probe = Math.min(bytes.length, BINARY_PROBE_BYTES);
  for (let i = 0; i < probe; i++) if (bytes[i] === 0) return null;
  const start = bytes.length >= 3 && bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf ? 3 : 0;
  let text = Buffer.from(bytes.buffer, bytes.byteOffset + start, bytes.length - start)
    .toString('utf8')
    .replace(/\r\n?/g, '\n')
    .replace(/\t/g, '    ');
  if (text.endsWith('\n')) text = text.slice(0, -1);
  if (text.trim() === '') return null;
  const all = text.split('\n');
  return {
    lines: all.slice(0, TEXT_EXPANDED_LINES).map(clipLine),
    more: all.length > TEXT_EXPANDED_LINES,
  };
}
export function shownText(preview: TextPreview, expanded: boolean): string[] {
  const lines = preview.lines.slice(0, expanded ? TEXT_EXPANDED_LINES : TEXT_PREVIEW_LINES);
  return expanded && preview.more ? [...lines, '…'] : lines;
}
export function textFolds(preview: TextPreview): boolean {
  return preview.lines.length > TEXT_PREVIEW_LINES || preview.more;
}

export const GALLERY_MAX_WIDTH = 360;
export const GALLERY_GAP = 4;
const GALLERY_SHOWN = 4;

export type GalleryTile = {
  index: number;
  col: number;
  row: number;
  rowSpan: 1 | 2;
  x: number;
  y: number;
  width: number;
  height: number;
  more: number;
};

export type GalleryLayout = {
  shown: number;
  more: number;
  rows: number;
  cell: number;
  rowHeight: number;
  width: number;
  height: number;
  tiles: GalleryTile[];
};
export function gallery(n: number, available: number = GALLERY_MAX_WIDTH): GalleryLayout | null {
  if (!Number.isInteger(n) || n < 2) return null;
  const total = Math.max(Math.floor(Math.min(available, GALLERY_MAX_WIDTH)), GALLERY_GAP + 2);
  const cell = Math.floor((total - GALLERY_GAP) / 2);
  const rowHeight = n === 2 ? cell : Math.round((cell * 3) / 4);
  const shown = Math.min(n, GALLERY_SHOWN);
  const more = n > GALLERY_SHOWN ? n - GALLERY_SHOWN : 0;
  const rows = n === 2 ? 1 : 2;
  const places: [number, number, 1 | 2][] =
    n === 2 ? [[0, 0, 1], [1, 0, 1]]
    : n === 3 ? [[0, 0, 2], [1, 0, 1], [1, 1, 1]]
    : [[0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];
  const tiles = places.map(([col, row, rowSpan], index): GalleryTile => ({
    index,
    col,
    row,
    rowSpan,
    x: col * (cell + GALLERY_GAP),
    y: row * (rowHeight + GALLERY_GAP),
    width: cell,
    height: rowSpan === 2 ? 2 * rowHeight + GALLERY_GAP : rowHeight,
    more: index === GALLERY_SHOWN - 1 ? more : 0,
  }));
  return {
    shown,
    more,
    rows,
    cell,
    rowHeight,
    width: 2 * cell + GALLERY_GAP,
    height: rows * rowHeight + (rows - 1) * GALLERY_GAP,
    tiles,
  };
}

function isGalleryImage(a: Fields, siblings: readonly unknown[]): boolean {
  const source = str(a.image_url);
  if (source === null || str(a.message_link) !== null) return false;
  if (str(a.description) !== null || str(a.text) !== null) return false;
  if (source.endsWith('#thumbnail')) return false;
  const link = str(a.title_link);
  if (link !== null && link !== source && a.type !== 'file') return false;
  const title = str(a.title);
  if (link === null && title !== null) {
    const previewOf = siblings.some((other) => {
      if (other === a || typeof other !== 'object' || other === null) return false;
      const o = other as Fields;
      return str(o.image_url) === null && str(o.title_link) !== null && str(o.title) === title;
    });
    if (previewOf) return false;
  }
  return true;
}

export function galleryMembers(
  attachments: readonly unknown[],
  eligible: (attachment: unknown, index: number) => boolean = () => true,
): number[] {
  const members = attachments.flatMap((a, i) =>
    typeof a === 'object' && a !== null && eligible(a, i) && isGalleryImage(a as Fields, attachments) ? [i] : [],
  );
  return members.length >= 2 ? members : [];
}
