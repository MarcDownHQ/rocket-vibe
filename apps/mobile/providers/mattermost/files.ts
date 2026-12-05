/**
 * A channel's files (probed on 11.11): Mattermost has no per-channel route,
 * so `POST /teams/<team>/files/search` with `in:<channel name>`, which also
 * finds a DM's or a group's files from any team of mine. Newest first;
 * `per_page` is not honoured for small values, so pages go 0, 1, 2... until
 * an empty one.
 */

import { ROOM_FILES_UNAVAILABLE, type RoomFile, type RoomFilePage } from '../../lib/provider.ts';
import { bareMime, fileKind } from '../../lib/roomFiles.ts';
import { type MmClient, MmError } from './client.ts';
import type { MmDirectory } from './directory.ts';

export const MM_FILE_PAGE = 60;
const FILES = '/api/v4/files';

type Doc = Record<string, unknown>;
const text = (value: unknown): string | null => (typeof value === 'string' && value !== '' ? value : null);

export function mmFilePageIndex(cursor: string | null): number {
  const n = cursor === null ? 0 : Number(cursor);
  return Number.isSafeInteger(n) && n >= 0 ? n : 0;
}

/** The search answer's files of `rid`, deleted ones left out; `authorOf` names a user id. */
export function mmFilePage(response: Doc, rid: string, page: number, authorOf: (userId: string) => string): RoomFilePage {
  const order = Array.isArray(response.order) ? response.order : [];
  const infos = typeof response.file_infos === 'object' && response.file_infos !== null ? (response.file_infos as Record<string, Doc>) : {};
  const files = order.flatMap((key): RoomFile[] => {
    const info = typeof key === 'string' ? infos[key] : undefined;
    const id = text(info?.id);
    if (info === undefined || id === null || info.channel_id !== rid || (typeof info.delete_at === 'number' && info.delete_at > 0)) return [];
    const mime = bareMime(info.mime_type);
    const kind = fileKind(mime);
    const path = `${FILES}/${encodeURIComponent(id)}`;
    const user = text(info.user_id);
    return [{
      id,
      messageId: text(info.post_id),
      name: text(info.name) ?? id,
      mime,
      kind,
      size: typeof info.size === 'number' && info.size >= 0 ? info.size : null,
      ts: typeof info.create_at === 'number' ? info.create_at : 0,
      author: user === null ? '' : authorOf(user),
      source: { path, thumbnail: kind === 'image' && info.has_preview_image === true ? `${path}/thumbnail` : null, encryption: null },
    }];
  });
  return { files, next: order.length > 0 ? String(page + 1) : null };
}

/** A server or a kChat answer that means the list is not offered, rather than a failure. */
function unavailable(error: unknown): boolean {
  return error instanceof MmError && [400, 404, 405, 422, 501].includes(error.status);
}

export class MmRoomFiles {
  private readonly scopes = new Map<string, { team: string | null; name: string }>();
  private readonly client: MmClient;
  private readonly directory: MmDirectory;

  constructor(client: MmClient, directory: MmDirectory) {
    this.client = client;
    this.directory = directory;
  }

  private async scope(rid: string): Promise<{ team: string | null; name: string }> {
    const known = this.scopes.get(rid);
    if (known !== undefined) return known;
    const channel = await this.client.get<Doc>(`/channels/${encodeURIComponent(rid)}`);
    const name = text(channel.name);
    if (name === null || /[\s"]/.test(name)) throw new Error('Channel name unavailable.');
    let team = text(channel.team_id);
    if (team === null) team = text((await this.client.get<Doc[]>('/users/me/teams'))[0]?.id);
    const scope = { team, name };
    this.scopes.set(rid, scope);
    return scope;
  }

  async page(rid: string, cursor: string | null): Promise<RoomFilePage> {
    const page = mmFilePageIndex(cursor);
    const { team, name } = await this.scope(rid);
    if (team === null) return { files: [], next: null };
    let response: Doc;
    try {
      response = await this.client.post<Doc>(`/teams/${encodeURIComponent(team)}/files/search`, {
        body: { terms: `in:${name}`, is_or_search: false, page, per_page: MM_FILE_PAGE },
      });
    } catch (e) {
      if (unavailable(e)) throw new Error(ROOM_FILES_UNAVAILABLE);
      throw e;
    }
    const infos = typeof response.file_infos === 'object' && response.file_infos !== null ? Object.values(response.file_infos as Record<string, Doc>) : [];
    await this.directory.ensure(infos.flatMap((i) => (typeof i.user_id === 'string' ? [i.user_id] : []))).catch(() => {});
    return mmFilePage(response, rid, page, (id) => {
      const user = this.directory.user(id);
      return user?.displayName ?? user?.username ?? '';
    });
  }
}
