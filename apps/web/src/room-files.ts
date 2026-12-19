import type { FileDescriptor, Message, SearchPage } from "./protocol";
import { attachmentKind } from "./attachment-kind.ts";

export type RoomFileKind = "image" | "video" | "audio" | "file";
export interface RoomFile {
  id: string;
  messageId: string | null;
  name: string;
  mime: string;
  kind: RoomFileKind;
  size: number | null;
  ts: number;
  author: string;
  source: FileDescriptor;
}
export interface RoomFilePage {
  files: RoomFile[];
  next: string | null;
}
export const ROOM_FILES_LIMIT = 50;

export function fileKind(mime: string, name = ""): RoomFileKind {
  const type = mime.toLowerCase();
  if (type.startsWith("image/") && !type.includes("svg")) return "image";
  const kind = attachmentKind(mime, name);
  return kind === "video" || kind === "audio" ? kind : "file";
}
export const isMedia = (file: RoomFile): boolean =>
  file.kind === "image" || file.kind === "video";

function position(message: Message): bigint | undefined {
  try {
    return BigInt(message.position);
  } catch {
    return undefined;
  }
}
function newer(a: Message, b: Message): number {
  const left = position(a),
    right = position(b);
  if (left !== undefined && right !== undefined && left !== right)
    return left > right ? -1 : 1;
  return Date.parse(b.created_at) - Date.parse(a.created_at);
}
export function messageFiles(message: Message): RoomFile[] {
  if (message.deleted || message.system || !message.files?.length) return [];
  const size = (bytes: string) => {
    const value = Number(bytes);
    return Number.isFinite(value) && value >= 0 ? value : null;
  };
  return message.files.map((file) => ({
    id: file.id,
    messageId: message.id,
    name: file.filename || file.media_type || file.id,
    mime: file.media_type || "",
    kind: fileKind(file.media_type || "", file.filename || ""),
    size: size(file.bytes),
    ts: Date.parse(message.created_at) || 0,
    author: message.author.display_name || message.author.username,
    source: file,
  }));
}
export function roomFiles(messages: Iterable<Message>): RoomFile[] {
  return [...messages].sort(newer).flatMap(messageFiles);
}
export function filesPath(room: string, before: string | null): string {
  return (
    "/api/v1/rooms/" +
    encodeURIComponent(room) +
    "/files?limit=" +
    ROOM_FILES_LIMIT +
    (before ? "&before=" + encodeURIComponent(before) : "")
  );
}
export function serverPage(page: SearchPage): RoomFilePage {
  const last = page.messages.at(-1);
  return {
    files: roomFiles(page.messages),
    next: page.has_more && last ? last.position : null,
  };
}
export function localPage(
  messages: Iterable<Message>,
  room: string,
): RoomFilePage {
  const own = [...messages].filter((message) => message.room_id === room);
  return { files: roomFiles(own), next: null };
}
export interface RoomFilesSource {
  encrypted: boolean;
  listing: boolean;
  request(path: string): Promise<SearchPage>;
  local(): Iterable<Message>;
}
export async function fetchRoomFiles(
  room: string,
  before: string | null,
  source: RoomFilesSource,
): Promise<RoomFilePage> {
  if (source.encrypted || !source.listing)
    return localPage(source.local(), room);
  return serverPage(await source.request(filesPath(room, before)));
}
export function mergeFiles(
  existing: readonly RoomFile[],
  incoming: readonly RoomFile[],
): RoomFile[] {
  const seen = new Set(existing.map((file) => file.id));
  const merged = [...existing];
  for (const file of incoming)
    if (!seen.has(file.id)) {
      seen.add(file.id);
      merged.push(file);
    }
  return merged;
}
