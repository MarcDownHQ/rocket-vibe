/**
 * What an account connected with the app closed announces: one notification
 * per conversation, taken back once it is read. Node-pure;
 * `ui/backgroundTask.ts` owns the connection and the system notifications.
 */

import type { LocalMessage } from '@rocket-vibe/provider-api/rows';

export type RoomState = {
  rid: string;
  type: string;
  title: string;
  lastMessage: string | null;
  lastMessageTs: number | null;
  unread: number;
  mentions: number;
  alert: boolean;
};

export type Notice =
  | { kind: 'show'; rid: string; type: string; title: string; count: number; author: string | null; message: LocalMessage | null; preview: string | null }
  | { kind: 'withdraw'; rid: string };

/** The most conversations read back after a gap: each one is a request. */
export const READ_BACK = 6;

type Options = {
  me: string;
  /** Does this message name me, where the unread counts do not say (Teams)? */
  namesMe?: (message: LocalMessage) => boolean;
  /** A room's messages after `since`, read from the server: what a gap hid. */
  read: (room: RoomState, since: number) => Promise<LocalMessage[]>;
};

export class BackgroundNotices {
  private readonly known = new Map<string, { ts: number; mentions: number; unread: boolean }>();
  private readonly counts = new Map<string, number>();
  private started = false;
  private readonly options: Options;

  constructor(options: Options) {
    this.options = options;
  }

  /** The rooms as they stood before connecting. None: a first sync has nothing to compare to. */
  begin(rooms: readonly RoomState[]): void {
    this.started = rooms.length > 0;
    for (const room of rooms) this.learn(room);
  }

  async look(rooms: readonly RoomState[], heard: readonly LocalMessage[]): Promise<Notice[]> {
    if (!this.started) {
      this.begin(rooms);
      return [];
    }
    const notices: Notice[] = [];
    let readBack = 0;
    for (const room of [...rooms].sort((a, b) => (b.lastMessageTs ?? 0) - (a.lastMessageTs ?? 0))) {
      const before = this.known.get(room.rid);
      this.learn(room);
      if (!isUnread(room)) {
        this.counts.delete(room.rid);
        if (before?.unread === true) notices.push({ kind: 'withdraw', rid: room.rid });
        continue;
      }
      const since = before?.ts ?? 0;
      const moved = (room.lastMessageTs ?? 0) > since;
      const mentioned = room.mentions > (before?.mentions ?? 0);
      const direct = room.type === 'd';
      if (!moved && !mentioned) continue;
      if (!direct && !mentioned && this.options.namesMe === undefined) continue;

      let messages = heard.filter((m) => m.rid === room.rid && m.ts > since);
      const live = messages.length > 0;
      if (!live && readBack < READ_BACK) {
        readBack++;
        messages = await this.options.read(room, since).catch(() => []);
      }
      const others = messages.filter((m) => m.authorId !== this.options.me && m.systemType === null && m.editedAt === null);
      if (live && others.length === 0) continue;
      const named = others.filter((m) => this.options.namesMe?.(m) === true);
      if (!direct && !mentioned && named.length === 0) continue;

      const wanted = (direct || mentioned ? others : named).sort((a, b) => a.ts - b.ts);
      const newest = wanted.at(-1) ?? null;
      const count = (this.counts.get(room.rid) ?? 0) + Math.max(1, wanted.length);
      this.counts.set(room.rid, count);
      notices.push({
        kind: 'show', rid: room.rid, type: room.type, title: room.title, count,
        author: newest?.authorAlias ?? newest?.authorName ?? null, message: newest, preview: room.lastMessage,
      });
    }
    return notices;
  }

  private learn(room: RoomState): void {
    const before = this.known.get(room.rid);
    this.known.set(room.rid, { ts: Math.max(before?.ts ?? 0, room.lastMessageTs ?? 0), mentions: room.mentions, unread: isUnread(room) });
  }
}

function isUnread(room: RoomState): boolean {
  return room.unread > 0 || room.mentions > 0 || room.alert;
}

/** A message in one line: its words, or the file it carries. */
export function noticeText(
  message: LocalMessage | null,
  preview: string | null,
  spell: (text: string) => string,
): string | null {
  const text = message === null ? preview : message.text;
  if (text !== null && text.trim() !== '') return spell(text).trim();
  const title = message === null ? null : fileTitle(message.attachments);
  return title === null ? null : `📎 ${title}`;
}

function fileTitle(raw: string | null): string | null {
  if (raw === null) return null;
  try {
    const list: unknown = JSON.parse(raw);
    if (!Array.isArray(list)) return null;
    for (const item of list as unknown[]) {
      const title = (item as { title?: unknown } | null)?.title;
      if (typeof title === 'string' && title !== '') return title;
    }
  } catch {
    return null;
  }
  return null;
}
