/**
 * A room's "Media and files": the items every provider's list maps to, and the
 * same items read from the stored messages where the server has no list
 * (WhatsApp, Slack, Teams, encrypted rooms).
 */

import type { RoomFile, RoomFileKind } from './provider.ts';

export function fileKind(mime: string): RoomFileKind {
  const family = mime.split('/')[0];
  return family === 'image' || family === 'video' || family === 'audio' ? family : 'file';
}

/** `image/png; charset=...` to `image/png`, lowercase. */
export function bareMime(value: unknown): string {
  return typeof value === 'string' ? (value.split(';')[0] ?? '').trim().toLowerCase() : '';
}

export function isMedia(file: RoomFile): boolean {
  return file.kind === 'image' || file.kind === 'video';
}

type StoredAttachment = Record<string, unknown>;

const text = (value: unknown): string | null => (typeof value === 'string' && value !== '' ? value : null);
const count = (value: unknown): number | null => (typeof value === 'number' && Number.isFinite(value) && value >= 0 ? value : null);

function lastSegment(path: string): string {
  const segment = path.split(/[?#]/)[0]?.split('/').at(-1) ?? '';
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

/**
 * One stored attachment as a room file, `null` for what is not a posted file:
 * a quote, an integration or workflow card, a link preview, a social post.
 */
export function attachmentFile(
  attachment: StoredAttachment,
  message: { id: string; ts: number; author: string },
): RoomFile | null {
  if (attachment.message_link != null || attachment.native_card != null || attachment.native_social != null || attachment.permalink_preview === true) return null;
  const image = text(attachment.image_url);
  const video = text(attachment.video_url);
  const audio = text(attachment.audio_url);
  const link = text(attachment.title_link);
  if (image === null && video === null && audio === null && (link === null || attachment.type !== 'file')) return null;
  const kind: RoomFileKind = image !== null ? 'image' : video !== null ? 'video' : audio !== null ? 'audio' : 'file';
  const path = link ?? video ?? audio ?? image;
  if (path === null) return null;
  const mime = bareMime(attachment.image_type ?? attachment.video_type ?? attachment.audio_type ?? attachment.mime_type);
  const name = text(attachment.title) ?? lastSegment(path);
  return {
    id: text(attachment.fileId) ?? path,
    messageId: message.id,
    name,
    mime,
    kind,
    size: count(attachment.image_size) ?? count(attachment.video_size) ?? count(attachment.audio_size) ?? count(attachment.size),
    ts: message.ts,
    author: message.author,
    source: { path, thumbnail: kind === 'image' && image !== path ? image : null, encryption: attachment.encryption ?? null },
  };
}

/** A stored message, as much of it as the gallery reads. */
export type StoredFileMessage = {
  id: string;
  ts: number;
  authorName: string | null;
  authorAlias?: string | null;
  systemType: string | null;
  attachments: string | null;
};

function parsed(raw: string | null): StoredAttachment[] {
  if (raw === null) return [];
  try {
    const list = JSON.parse(raw) as unknown;
    return Array.isArray(list) ? list.filter((a): a is StoredAttachment => typeof a === 'object' && a !== null && !Array.isArray(a)) : [];
  } catch {
    return [];
  }
}

/** The files of the stored messages, newest first, each once. */
export function localRoomFiles(rows: readonly StoredFileMessage[]): RoomFile[] {
  const seen = new Set<string>();
  const out: RoomFile[] = [];
  for (const row of [...rows].sort((a, b) => b.ts - a.ts)) {
    if (row.systemType !== null) continue;
    const author = row.authorAlias ?? row.authorName ?? '';
    for (const attachment of parsed(row.attachments)) {
      const file = attachmentFile(attachment, { id: row.id, ts: row.ts, author });
      if (file === null || seen.has(file.id)) continue;
      seen.add(file.id);
      out.push(file);
    }
  }
  return out;
}

/** A new page after the known files: what it adds, never one already listed. */
export function appendFiles(known: readonly RoomFile[], page: readonly RoomFile[]): { files: RoomFile[]; added: number } {
  const ids = new Set(known.map((f) => f.id));
  const fresh = page.filter((f) => {
    if (ids.has(f.id)) return false;
    ids.add(f.id);
    return true;
  });
  return { files: [...known, ...fresh], added: fresh.length };
}
