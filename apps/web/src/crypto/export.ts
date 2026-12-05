import type { App } from "../app";
import type {
  EncryptedFile,
  FileDescriptor,
  Message,
  UserProfile,
} from "../protocol";
import { segment } from "../api";
import { personName } from "../presentation";
import { t } from "../i18n";
import {
  exportFile,
  startMissing,
  type ExportMessage,
  type ExportProgress,
} from "../chat-export";
import { cryptoAccess } from "./access";
import type {
  CryptoConversationAccess,
  CryptoMessage,
} from "./shared/cryptoConversations";

export interface EncryptedHistory {
  messages: ExportMessage[];
  complete: boolean;
  startMissing: boolean;
  error?: unknown;
  file(file: FileDescriptor): Promise<Blob>;
  close(): Promise<void>;
}

interface Walk {
  rows: CryptoMessage[];
  replies: Record<string, number>;
  complete: boolean;
}
async function walk(
  conversation: CryptoConversationAccess,
  signal: AbortSignal,
  seen: (rows: readonly CryptoMessage[]) => void,
): Promise<Walk> {
  let view = await conversation.refresh();
  while (view.catching_up) {
    signal.throwIfAborted();
    view = await conversation.refresh();
  }
  let rows = view.messages,
    older = view.has_older;
  const replies = { ...view.retained_replies };
  seen(rows);
  while (older) {
    signal.throwIfAborted();
    const before = rows.find((row) => row.position !== null)?.position;
    if (!before) break;
    const page = await conversation.refresh(before);
    if (!page.messages.length) break;
    rows = [...page.messages, ...rows];
    Object.assign(replies, page.retained_replies);
    older = page.has_older;
    seen(page.messages);
  }
  return { rows, replies, complete: !older };
}

const at = (message: Message) => Date.parse(message.created_at) || 0;

export async function encryptedHistory(
  app: App,
  room: string,
  plain: readonly Message[],
  signal: AbortSignal,
  progress: (state: ExportProgress) => void,
): Promise<EncryptedHistory> {
  const fence = app.roomFence(room);
  const access = await cryptoAccess(app, () => !signal.aborted && fence());
  const close = () => access.close();
  try {
    if ((await access.identity.view()).phase !== "ready")
      throw new Error(t("encryptedHint"));
    if (!(await access.group(room).read()).accepted)
      throw new Error(t("encryptedHint"));
  } catch (error) {
    await close();
    throw error;
  }
  const rows = new Map<string, CryptoMessage>();
  let oldest = plain.length ? at(plain[0]) : 0;
  const seen = (page: readonly CryptoMessage[]) => {
    for (const row of page) {
      if (row.status === "cancelled") continue;
      rows.set(row.id, row);
      const ts = Number(row.observed_at) * 1000;
      if (ts && (!oldest || ts < oldest)) oldest = ts;
    }
    progress({ messages: plain.length + rows.size, oldest });
  };
  let complete = true,
    error: unknown;
  try {
    const main = await walk(access.conversation(room), signal, seen);
    complete = main.complete;
    for (const [root, count] of Object.entries(main.replies)) {
      if (!count) continue;
      const thread = await walk(access.conversation(room, root), signal, seen);
      complete &&= thread.complete;
    }
  } catch (failure) {
    if (signal.aborted) {
      await close();
      throw signal.reason ?? failure;
    }
    complete = false;
    error = failure;
  }
  const people = new Map<string, string>();
  const name = async (row: CryptoMessage) => {
    let value = people.get(row.author);
    if (value === undefined) {
      try {
        const profile = await app.api.request<UserProfile>(
          "/api/v1/users/" + segment(row.author),
        );
        value = personName(profile.user);
      } catch {
        if (signal.aborted) throw signal.reason;
        value = row.author_label || row.author;
      }
      people.set(row.author, value);
    }
    return value;
  };
  const descriptors = new Map<string, EncryptedFile>();
  const ordered = [...rows.values()].sort((a, b) => {
    if (a.position === null || b.position === null)
      return a.position === b.position ? 0 : a.position === null ? 1 : -1;
    const left = BigInt(a.position),
      right = BigInt(b.position);
    return left === right ? 0 : left < right ? -1 : 1;
  });
  const clear: ExportMessage[] = [];
  for (const row of ordered) {
    signal.throwIfAborted();
    const files = (row.document.files ?? []).map((file) => {
      descriptors.set(file.id, file);
      return exportFile({
        id: file.id,
        room_id: room,
        encrypted: true,
        filename: file.filename,
        media_type: file.media_type,
        bytes: file.bytes,
        sha256: file.sha256,
      });
    });
    clear.push({
      id: row.id,
      ts: Number(row.observed_at) * 1000,
      author: await name(row),
      text: row.document.text,
      files,
    });
  }
  const oldestClear = clear.length
    ? Math.min(...clear.map((m) => m.ts))
    : undefined;
  return {
    messages: clear,
    complete,
    startMissing: startMissing(
      plain,
      app.account?.session.user.id,
      oldestClear,
    ),
    error,
    async file(file) {
      const descriptor = descriptors.get(file.id);
      if (!file.encrypted || !descriptor)
        return app.api.blob("/api/v1/files/" + segment(file.id));
      const object = await app.api.blob("/api/v1/files/" + segment(file.id));
      const opened = await access.bridge.openObject(
        descriptor,
        await object.arrayBuffer(),
      );
      const blob = new Blob([opened], { type: file.media_type });
      new Uint8Array(opened).fill(0);
      return blob;
    },
    close,
  };
}
