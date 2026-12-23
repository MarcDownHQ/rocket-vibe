/**
 * The open Rocket.Chat server's message limit, and the offer to send a longer
 * text as a file (`lib/longText.ts`). The limit is module state, read once per
 * session with `UI_Use_Real_Name` (`ui/realNames.ts`); until then nothing is
 * held back, and a refused message offers the file when it is retried.
 */

import * as Crypto from 'expo-crypto';
import * as FileSystem from 'expo-file-system/legacy';
import { Alert } from 'react-native';

import { LONG_TEXT_FILE, messageLimit, overLimit, splitLongText, type MessageLimit } from '../lib/longText.ts';
import type { FileOutbox } from '../lib/provider.ts';
import type { PendingFile } from './attachmentPreview.tsx';
import { validationMessage } from './fileValidation.ts';
import type { TranslateFn } from './messages.ts';
import { deleteIfTemporary } from './temporaryFiles.ts';
import { notify } from './toast.tsx';

let current: MessageLimit | null = null;

export function keepMessageLimit(settings: readonly { _id?: unknown; value?: unknown }[]): void {
  current = messageLimit(settings);
}

/** End of session: the next server has its own limit. */
export function clearMessageLimit(): void {
  current = null;
}

/** The server's limit when `text` is over it. An encrypted room has none: the server cannot read the text. */
export function tooLong(text: string, encrypted: boolean): MessageLimit | null {
  return encrypted ? null : overLimit(current, text);
}

/** Says a text is over the limit, and runs `send` when it is to go as a file, where the server takes one. */
export function offerFile(limit: MessageLimit, canAttach: boolean, t: TranslateFn, send: () => void): void {
  const asFile = limit.asFile && canAttach;
  Alert.alert(
    t('longText.title'),
    t(asFile ? 'longText.asFile' : 'longText.shorten', { max: limit.units }),
    asFile
      ? [
          { text: t('common.cancel'), style: 'cancel' },
          { text: t('longText.sendFile'), onPress: send },
        ]
      : [{ text: t('common.close'), style: 'cancel' }],
    { cancelable: true },
  );
}

/** A text's words, written to a file ready to attach. */
export async function textFile(words: string): Promise<PendingFile> {
  const uri = `${FileSystem.cacheDirectory ?? ''}${Crypto.randomUUID()}-${LONG_TEXT_FILE.name}`;
  await FileSystem.writeAsStringAsync(uri, words);
  const info = await FileSystem.getInfoAsync(uri);
  return { uri, ...LONG_TEXT_FILE, size: info.exists ? info.size : null };
}

/**
 * Retries a failed message. One over the server's limit cannot succeed: it is
 * offered as a file, and leaves the room once that file is queued.
 */
export function retryOrOfferFile(options: {
  message: { rid: string; text: string | null; threadId: string | null };
  encrypted: boolean;
  files: FileOutbox | null;
  t: TranslateFn;
  retry: () => void;
  discard: () => void;
}): void {
  const { message, files, t } = options;
  const text = message.text ?? '';
  const limit = tooLong(text, options.encrypted);
  if (limit === null) return options.retry();
  offerFile(limit, files !== null, t, () => {
    void (async () => {
      const { links, words } = splitLongText(text);
      const file = await textFile(words);
      try {
        await files!.send(message.rid, file, links === '' ? undefined : links, message.threadId);
      } catch (e) {
        void deleteIfTemporary(file.uri);
        throw e;
      }
      options.discard();
    })().catch((e: unknown) => notify(validationMessage(e, t) ?? t('room.uploadFailed')));
  });
}
