import { eq } from 'drizzle-orm';
import * as Haptics from 'expo-haptics';
import { useCallback } from 'react';
import type { LocalDatabase } from '../db/client.ts';
import { messages, rooms } from '../db/schema.ts';
import { ENCRYPTED_TYPE } from '../lib/normalize.ts';
import type { Provider } from '../lib/provider.ts';
import { firstAttachmentImage, localQuoteAttachment, messagePermalink, stripQuotePrefix } from '../lib/quote.ts';
import type { RestClient } from '../lib/rest.ts';
import { requestReply, type ReplyTarget } from './reply.ts';
import { useSession } from './session.tsx';
import { useSync } from './sync.tsx';

/** The composer a reply goes to: the room's, or a thread's inside it. */
export function replyKey(rid: string, thread: string | null | undefined): string {
  return typeof thread === 'string' ? `${rid}:${thread}` : rid;
}

/** The reply target of a quote built from the message's permalink (every server but Vibez). */
export function permalinkTarget(input: {
  client: RestClient;
  siteUrl: string | null;
  room: { type: string; name: string | null };
  message: { id: string; rid: string; authorName: string | null; text: string | null; attachments: string | null };
}): ReplyTarget {
  const { client, siteUrl, room, message } = input;
  const permalink = messagePermalink({
    baseUrl: client.baseUrl,
    siteUrl,
    type: room.type,
    name: room.name,
    rid: message.rid,
    msgId: message.id,
  });
  return {
    id: message.id,
    author: message.authorName,
    preview: stripQuotePrefix(message.text ?? '').trim() || null,
    permalink,
    localAttachment: localQuoteAttachment({
      permalink,
      author: message.authorName,
      text: message.text,
      attachments: message.attachments,
    }),
    previewImage: firstAttachmentImage(message.attachments),
  };
}

/**
 * Arms a quoted reply to a message straight from the timeline (the swipe),
 * with the rules the action sheet applies to its "Reply" row. `false` when
 * the message cannot be quoted: a system event, a read-only room, an
 * encrypted one outside Vibez, or a server without quotes.
 */
export async function quickReply(input: {
  base: LocalDatabase;
  client: RestClient;
  provider: Provider;
  siteUrl: string | null;
  id: string;
  thread: string | null;
}): Promise<boolean> {
  const { base, client, provider, siteUrl, id, thread } = input;
  const raw = (await base.select().from(messages).where(eq(messages.id, id)).limit(1))[0];
  if (raw === undefined) return false;
  const readable = raw.systemType === null || (raw.systemType === ENCRYPTED_TYPE && raw.text !== null);
  if (!readable || provider.capabilities.sending === false) return false;
  const room = (await base.select().from(rooms).where(eq(rooms.rid, raw.rid)).limit(1))[0];
  if (room?.readOnly === true) return false;
  const key = replyKey(raw.rid, thread);
  if (provider.native) {
    if (provider.capabilities.quotes !== true) return false;
    const selection = await provider.native.store.quoteSelection(raw.rid, id).catch(() => null);
    if (selection === null) return false;
    requestReply(key, {
      id, author: raw.authorName, preview: raw.text?.trim() || null,
      permalink: '', localAttachment: '[]', previewImage: null, native: selection,
    });
    return true;
  }
  if (room?.encrypted === true) return false;
  if (client.kind !== 'rocketchat' && provider.capabilities.quotes !== true) return false;
  requestReply(key, permalinkTarget({
    client,
    siteUrl,
    room: { type: room?.type ?? 'c', name: room?.name ?? null },
    message: { id, rid: raw.rid, authorName: raw.authorName, text: raw.text, attachments: raw.attachments },
  }));
  return true;
}

/** The timeline's swipe handler: arms the reply, or a warning tick when the message cannot be quoted. */
export function useQuickReply(thread: string | null): (id: string) => void {
  const { state } = useSession();
  const sync = useSync();
  const base = sync.phase === 'ready' ? sync.base : null;
  const provider = sync.phase === 'ready' ? sync.provider : null;
  const client = state.phase === 'connected' ? state.client : null;
  const siteUrl = state.phase === 'connected' ? state.session.siteUrl : null;
  return useCallback((id: string) => {
    if (base === null || provider === null || client === null) return;
    void quickReply({ base, client, provider, siteUrl, id, thread })
      .catch(() => false)
      .then((armed) => {
        if (!armed) void Haptics.notificationAsync(Haptics.NotificationFeedbackType.Warning);
      });
  }, [base, provider, client, siteUrl, thread]);
}
