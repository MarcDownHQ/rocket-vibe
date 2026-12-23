/**
 * A text over the Rocket.Chat server's limit (`Message_MaxAllowedSize`): every
 * send of it is refused, so the app offers it as a text file instead, as the
 * server's own client does (`Message_AllowConvertLongMessagesToAttachment`).
 */

import { stripQuotePrefix } from './quote.ts';

export const LONG_TEXT_FILE = { name: 'message.txt', type: 'text/plain' } as const;
export const MESSAGE_LIMIT_SETTINGS = [
  'Message_MaxAllowedSize',
  'Message_AllowConvertLongMessagesToAttachment',
  'FileUpload_Enabled',
];

export type MessageLimit = {
  /** UTF-16 units, as the server counts: `String.length`. */
  units: number;
  /** Whether a longer text may go as a file. */
  asFile: boolean;
};

/** `null` when the server limits nothing. */
export function messageLimit(settings: readonly { _id?: unknown; value?: unknown }[]): MessageLimit | null {
  const get = (id: string) => settings.find((s) => s._id === id)?.value;
  const units = get('Message_MaxAllowedSize');
  if (typeof units !== 'number' || units <= 0) return null;
  return {
    units,
    asFile: get('Message_AllowConvertLongMessagesToAttachment') !== false && get('FileUpload_Enabled') !== false,
  };
}

/** The limit when `text` is over it. */
export function overLimit(limit: MessageLimit | null, text: string): MessageLimit | null {
  return limit !== null && text.trim().length > limit.units ? limit : null;
}

/** `text` cut for a file: its quote links, which stay the message, and the words. */
export function splitLongText(text: string): { links: string; words: string } {
  const words = stripQuotePrefix(text);
  return { links: text.slice(0, text.length - words.length).trim(), words: words.trim() };
}
