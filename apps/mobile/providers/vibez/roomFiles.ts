/** `GET /api/v1/rooms/{room}/files` (`Capabilities.room_files`) as the gallery's pages. */
import type { RoomFilePage } from '../../lib/provider.ts';
import { attachmentFile } from '../../lib/roomFiles.ts';
import { nativeFileAttachments } from './fileDescriptors.ts';
import type { Message } from './protocol.generated.ts';

/** Each message's files as room files; the next page reads before the last message's position. */
export function vibezFilePage(messages: readonly Message[], more: boolean): RoomFilePage {
  const files = messages.flatMap((message) => {
    const ts = Date.parse(message.created_at);
    const author = message.author.display_name || message.author.username;
    return nativeFileAttachments(message.files ?? [], message.room_id).flatMap((attachment) => {
      const file = attachmentFile(attachment, { id: message.id, ts: Number.isFinite(ts) ? ts : 0, author });
      return file === null ? [] : [file];
    });
  });
  const last = messages.at(-1);
  return { files, next: more && last !== undefined ? last.position : null };
}
