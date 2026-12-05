/**
 * A room's files from `{channels|groups|im}.files` (probed on 8.5.1): newest
 * upload first, paged by offset, each with its `typeGroup` and uploader, and
 * no message id.
 */

import type { RoomFile, RoomFilePage } from '../../lib/provider.ts';
import { bareMime, fileKind } from '../../lib/roomFiles.ts';

/** Files per page of the gallery. */
export const FILE_PAGE = 50;

/** The listing route of a room type; a discussion or team room is a channel or a group too. */
export function filesRoute(type: string): string {
  return type === 'd' ? 'im.files' : type === 'p' ? 'groups.files' : 'channels.files';
}

type Raw = Record<string, unknown>;
const text = (value: unknown): string | null => (typeof value === 'string' && value !== '' ? value : null);

export function rcRoomFile(raw: Raw): RoomFile | null {
  const id = text(raw._id);
  const name = text(raw.name);
  if (id === null || name === null || raw.complete === false || raw.uploading === true) return null;
  const mime = bareMime(raw.type);
  const group = text(raw.typeGroup);
  const kind = group === 'image' || group === 'video' || group === 'audio' ? group : fileKind(mime);
  const user = typeof raw.user === 'object' && raw.user !== null ? (raw.user as Raw) : {};
  const uploaded = typeof raw.uploadedAt === 'string' ? Date.parse(raw.uploadedAt) : NaN;
  const path = text(raw.path) ?? `/file-upload/${encodeURIComponent(id)}/${encodeURIComponent(name)}`;
  return {
    id,
    messageId: null,
    name,
    mime,
    kind,
    size: typeof raw.size === 'number' && raw.size >= 0 ? raw.size : null,
    ts: Number.isFinite(uploaded) ? uploaded : 0,
    author: text(user.name) ?? text(user.username) ?? '',
    source: { path: path.startsWith('/') ? path : `/${path}`, thumbnail: null, encryption: null },
  };
}

export function rcFilePage(response: { files?: unknown; total?: unknown }, offset: number): RoomFilePage {
  const raw = Array.isArray(response.files) ? (response.files as unknown[]) : [];
  const files = raw.flatMap((f) => {
    const file = typeof f === 'object' && f !== null ? rcRoomFile(f as Raw) : null;
    return file === null ? [] : [file];
  });
  const reached = offset + raw.length;
  const total = typeof response.total === 'number' ? response.total : null;
  const more = raw.length > 0 && (total === null ? raw.length >= FILE_PAGE : reached < total);
  return { files, next: more ? String(reached) : null };
}

/** The offset a cursor stands for; a cursor not of ours starts over. */
export function rcFileOffset(cursor: string | null): number {
  const n = cursor === null ? 0 : Number(cursor);
  return Number.isSafeInteger(n) && n >= 0 ? n : 0;
}
