import type {
  FileDescriptor,
  Message,
  MessagePage,
  ThreadPage,
} from "./protocol";
import { personName, systemText } from "./presentation.ts";

export type ExportKind =
  "image" | "video" | "gif" | "audio" | "voice" | "sticker" | "document";
export interface ExportFile {
  kind: ExportKind;
  mime: string;
  name: string;
  source: FileDescriptor;
}
export interface ExportMessage {
  id: string;
  ts: number;
  author: string;
  text: string;
  deleted?: boolean;
  system?: string;
  files: ExportFile[];
}
export type ExportReason =
  "failed" | "encrypted_start" | "encrypted_unreadable" | "missing_media";
export interface ExportProgress {
  messages: number;
  oldest: number;
}
export const EXPORT_PAGE = 100;

const pad = (value: number, width = 2) => String(value).padStart(width, "0");
export function stamp(ts: number): string {
  const d = new Date(ts);
  return (
    pad(d.getDate()) +
    "/" +
    pad(d.getMonth() + 1) +
    "/" +
    pad(d.getFullYear(), 4) +
    ", " +
    pad(d.getHours()) +
    ":" +
    pad(d.getMinutes())
  );
}
export function localDay(ts: number): string {
  const d = new Date(ts);
  return pad(d.getFullYear(), 4) + pad(d.getMonth() + 1) + pad(d.getDate());
}

export function render(
  line: Pick<ExportMessage, "ts" | "author" | "text" | "deleted" | "system">,
  media: { file: string | null } | null,
): string | null {
  const when = stamp(line.ts);
  if (line.system !== undefined && !line.deleted)
    return when + " - " + line.system + "\n";
  let body: string;
  if (line.deleted) body = "This message was deleted";
  else if (media) {
    const shown =
      media.file === null ? "<Media omitted>" : media.file + " (file attached)";
    body = line.text ? shown + "\n" + line.text : shown;
  } else if (!line.text) return null;
  else body = line.text;
  body = body.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  return when + " - " + line.author + ": " + body + "\n";
}

const unsafe = /[\p{Cc}/\\:*?"<>|]/u;
const edge = /^[.\p{White_Space}]+|[.\p{White_Space}]+$/gu;
export function safeName(name: string): string {
  const cleaned = Array.from(name)
    .map((c) => (unsafe.test(c) ? "_" : c))
    .slice(0, 120)
    .join("");
  return cleaned.replace(edge, "") || "chat";
}

function extensionOf(mime: string): string {
  switch ((mime.split(";")[0] ?? "").trim()) {
    case "image/jpeg":
      return ".jpg";
    case "image/png":
      return ".png";
    case "image/webp":
      return ".webp";
    case "image/gif":
      return ".gif";
    case "video/mp4":
      return ".mp4";
    case "audio/ogg":
      return ".ogg";
    case "audio/mpeg":
      return ".mp3";
    case "audio/mp4":
      return ".m4a";
    case "application/pdf":
      return ".pdf";
    case "text/plain":
      return ".txt";
    case "application/zip":
      return ".zip";
    default:
      return "";
  }
}
function nameExtension(name: string): string | null {
  const base = name.split("/").pop() ?? "";
  if (!base || base === "..") return null;
  const dot = base.lastIndexOf(".");
  if (dot <= 0) return null;
  const ext = base.slice(dot + 1);
  return ext && new TextEncoder().encode(ext).length < 8 ? "." + ext : null;
}
export function mediaExtension(
  kind: string,
  mime: string,
  name: string,
): string {
  const fromName = nameExtension(name);
  if (fromName) return fromName;
  const ext = extensionOf(mime);
  if (ext) return ext;
  switch (kind) {
    case "image":
      return ".jpg";
    case "video":
    case "gif":
      return ".mp4";
    case "voice":
    case "audio":
      return ".ogg";
    case "sticker":
      return ".webp";
    default:
      return "";
  }
}

export class MediaNames {
  private counter = 0;
  private used = new Set<string>();
  private lastCounted = false;
  next(kind: string, mime: string, fileName: string, day: string): string {
    const ext = mediaExtension(kind, mime, fileName);
    const own = kind === "document" && fileName !== "";
    let name: string;
    if (own) name = safeName(fileName);
    else {
      const prefix =
        kind === "image"
          ? "IMG"
          : kind === "video" || kind === "gif"
            ? "VID"
            : kind === "audio"
              ? "AUD"
              : kind === "voice"
                ? "PTT"
                : kind === "sticker"
                  ? "STK"
                  : "DOC";
      this.counter += 1;
      name = prefix + "-" + day + "-WA" + pad(this.counter, 4) + ext;
    }
    this.lastCounted = !own;
    const dot = name.lastIndexOf(".");
    const [stem, tail] =
      dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
    let unique = name;
    for (let n = 2; this.used.has(unique); n++)
      unique = stem + " (" + n + ")" + tail;
    this.used.add(unique);
    return unique;
  }
  undo(name: string): void {
    this.used.delete(name);
    if (this.lastCounted) {
      this.counter -= 1;
      this.lastCounted = false;
    }
  }
}

export function fileKind(file: FileDescriptor): ExportKind {
  const type = (file.media_type || "").toLowerCase();
  if (type.startsWith("audio/"))
    return (file.filename || "").startsWith("voice-") ? "voice" : "audio";
  if (type.startsWith("image/") && !type.includes("svg")) return "image";
  if (type.startsWith("video/")) return "video";
  return "document";
}
export function exportFile(file: FileDescriptor): ExportFile {
  return {
    kind: fileKind(file),
    mime: file.media_type || "",
    name: file.filename || "",
    source: file,
  };
}
export function fromMessage(message: Message): ExportMessage {
  return {
    id: message.id,
    ts: Date.parse(message.created_at) || 0,
    author: personName(message.author),
    text: message.deleted ? "" : message.text,
    deleted: !!message.deleted,
    system: message.system ? systemText(message) : undefined,
    files:
      message.deleted || message.system
        ? []
        : (message.files ?? []).map(exportFile),
  };
}

export async function writeExport(
  messages: readonly ExportMessage[],
  media: ((file: ExportFile, name: string) => Promise<boolean>) | null,
  cancelled: () => boolean = () => false,
): Promise<{ text: string; missing: number }> {
  const names = new MediaNames();
  let text = "",
    missing = 0;
  for (const message of messages) {
    if (cancelled()) throw new DOMException("Aborted", "AbortError");
    if (
      message.deleted ||
      message.system !== undefined ||
      !message.files.length
    ) {
      text += render(message, null) ?? "";
      continue;
    }
    for (const [index, file] of message.files.entries()) {
      let shown: string | null = null;
      if (media) {
        const name = names.next(
          file.kind,
          file.mime,
          file.name,
          localDay(message.ts),
        );
        if (await media(file, name)) shown = name;
        else {
          names.undo(name);
          missing++;
        }
      }
      text +=
        render(
          { ...message, text: index === 0 ? message.text : "" },
          { file: shown },
        ) ?? "";
    }
  }
  return { text, missing };
}

export function exportName(
  room: string,
  media: boolean,
  partial: boolean,
): string {
  return (
    "WhatsApp Chat with " +
    safeName(room) +
    (partial ? " (partial)" : "") +
    (media ? ".zip" : ".txt")
  );
}

const position = (message: Message): bigint => {
  try {
    return BigInt(message.position);
  } catch {
    return 0n;
  }
};
const at = (message: Message) => Date.parse(message.created_at) || 0;
export function chronological(messages: Iterable<Message>): Message[] {
  const seen = new Map<string, Message>();
  for (const message of messages) seen.set(message.id, message);
  return [...seen.values()].sort((a, b) => {
    const left = position(a),
      right = position(b);
    if (left !== right) return left < right ? -1 : 1;
    return Date.parse(a.created_at) - Date.parse(b.created_at);
  });
}

export interface HistorySource {
  request<T>(path: string): Promise<T>;
  signal: AbortSignal;
  progress(state: ExportProgress): void;
  wait?(ms: number, signal: AbortSignal): Promise<void>;
}
export interface History {
  messages: Message[];
  complete: boolean;
  error?: unknown;
}
const rateLimited = (error: unknown): number | undefined =>
  error &&
  typeof error === "object" &&
  "status" in error &&
  error.status === 429
    ? Math.max(1, Number((error as { retryAfter?: number }).retryAfter) || 1)
    : undefined;
export function sleep(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal.aborted) return reject(signal.reason);
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", stop);
      resolve();
    }, ms);
    const stop = () => {
      clearTimeout(timer);
      reject(signal.reason);
    };
    signal.addEventListener("abort", stop, { once: true });
  });
}
async function patient<T>(source: HistorySource, path: string): Promise<T> {
  for (;;) {
    source.signal.throwIfAborted();
    try {
      return await source.request<T>(path);
    } catch (error) {
      const seconds = rateLimited(error);
      if (seconds === undefined) throw error;
      await (source.wait ?? sleep)(seconds * 1000, source.signal);
    }
  }
}
const segment = encodeURIComponent;
export function historyPath(room: string, before: string | null): string {
  return (
    "/api/v1/rooms/" +
    segment(room) +
    "/messages?limit=" +
    EXPORT_PAGE +
    (before ? "&before=" + segment(before) : "")
  );
}
export function threadPath(root: string, before: string | null): string {
  return (
    "/api/v1/messages/" +
    segment(root) +
    "/thread?limit=" +
    EXPORT_PAGE +
    (before ? "&before=" + segment(before) : "")
  );
}
const oldestOf = (messages: readonly Message[]): string | null => {
  let oldest: Message | undefined;
  for (const message of messages)
    if (!oldest || position(message) < position(oldest)) oldest = message;
  return oldest?.position ?? null;
};
export async function roomHistory(
  room: string,
  source: HistorySource,
): Promise<History> {
  const found = new Map<string, Message>();
  let oldest = 0;
  const keep = (messages: readonly Message[]) => {
    for (const message of messages) {
      found.set(message.id, message);
      const ts = Date.parse(message.created_at);
      if (ts && (!oldest || ts < oldest)) oldest = ts;
    }
    source.progress({ messages: found.size, oldest });
  };
  const done = (complete: boolean, error?: unknown): History => ({
    messages: chronological(found.values()),
    complete,
    error,
  });
  source.progress({ messages: 0, oldest: 0 });
  try {
    let before: string | null = null;
    for (;;) {
      const page: MessagePage = await patient<MessagePage>(
        source,
        historyPath(room, before),
      );
      keep(page.messages);
      const next = oldestOf(page.messages);
      if (!page.has_more || !next || next === before) break;
      before = next;
    }
    const roots = [...found.values()].filter(
      (message) => !message.reply_to && Number(message.thread?.replies) > 0,
    );
    for (const root of roots) {
      let cursor: string | null = null;
      for (;;) {
        const page: ThreadPage = await patient<ThreadPage>(
          source,
          threadPath(root.id, cursor),
        );
        keep(page.messages.filter((reply) => reply.id !== root.id));
        const next = oldestOf(page.messages);
        if (!page.has_more || !next || next === cursor) break;
        cursor = next;
      }
    }
  } catch (error) {
    if (source.signal.aborted) throw source.signal.reason ?? error;
    return done(false, error);
  }
  return done(true);
}

export function startMissing(
  plain: readonly Message[],
  me: string | undefined,
  oldestClear: number | undefined,
): boolean {
  const created = plain.find((m) => m.system?.kind === "room_created");
  const joins = plain
    .filter(
      (m) =>
        ((m.system?.kind === "member_joined" ||
          m.system?.kind === "room_created") &&
          m.author.id === me) ||
        (m.system?.kind === "member_added" && m.system.user.id === me),
    )
    .map(at);
  if (!created || !joins.length) return false;
  const joined = Math.min(...joins);
  return (
    joined - at(created) > 60000 &&
    (oldestClear === undefined || oldestClear > joined)
  );
}
