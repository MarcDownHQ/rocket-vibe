/**
 * Teams outbox and message actions. Teams mints the message id: the
 * optimistic row leaves with a client id derived from its own, which Teams
 * echoes on the message (`clientmessageid`), and that echo from me is what
 * proves a delivery, like the id Teams answers a send with. Teams never
 * deduplicates that client id: posted twice, it is two messages. A lost
 * answer, a replay of a row that may have gone out, or a retry looks for it
 * before ever sending again; a full window proves nothing.
 * Mirrors `pass_teams` in `apps/desktop/crates/rv-core/src/outbox.rs` and
 * `apps/desktop/crates/rv-core/src/teams/actions.rs`.
 */

import type { LocalMessage } from '@rocket-vibe/provider-api/rows';
import type { OutboxRow, OutboxStore } from '@rocket-vibe/provider-api/outbox';
import type { Ingest, Outbox } from '@rocket-vibe/provider-api/provider';
import { TeamsError } from './auth.ts';
import type { TeamsClient } from './client.ts';
import { cardSpan, composeEdit, composeMessage } from './compose.ts';
import { firstLink, linkEntry, youtubeEntry, youtubeId, youtubeVideo } from './linkPreviews.ts';
import { endpointId } from './trouter.ts';
import { Later } from './later.ts';
import { TeamsDirectory, int, learnMentioned, outgoingPost, markedUnread, mriOf, oneOnOneThread, quotedRow, reactionChange, reactionKey, replyQuote, replyTarget, splitId, str, unreadAgain } from './translate.ts';

type Doc = Record<string, unknown>;

const UNKNOWN = Symbol('delivery unknown');
const AMBIGUOUS = Symbol('delivery ambiguous');
const DELIVERY_UNCERTAIN = 'Delivery could not be confirmed. Check the conversation before retrying.';
const CHECK_DEPTH = 200;
const CLOCK_SKEW_MS = 120_000;
const VIEW = 'view=msnp24Equivalent%7CsupportsMessageProperties';
const PREVIEW_WITHIN_MS = 4_000;

/** The client id a queued row is sent with: digits, like Teams' own, and the same on every try. */
export function clientMessageId(rowId: string): string {
  const hex = [...rowId].filter((c) => /[0-9a-f]/i.test(c)).slice(0, 15).join('');
  return hex ? BigInt(`0x${hex}`).toString() : rowId;
}

/** The conversation a message goes to: a channel reply names its root. */
export function threadTarget(rid: string, threadId: string | null): string {
  const root = threadId === null ? null : splitId(threadId);
  return root ? `${rid};messageid=${root.server}` : rid;
}

/** A lost answer, not a refusal: the message may have gone out. */
const uncertain = (e: unknown) => !(e instanceof TeamsError) || e.status === 0 || e.status >= 500;
const deferred = (e: unknown) => e instanceof TeamsError && (e.status === 429 || e.status === 401);

/** The text as Teams HTML, a reply's leading link turned into the quote Teams
 *  shows; the quoted message gone, the reply goes alone, and unreadable for
 *  now, the reply waits. */
export async function composeWithQuote(client: TeamsClient, directory: TeamsDirectory, rid: string, text: string, everyone: string | null, title?: string) {
  const target = replyTarget(rid, text);
  const body = composeMessage(target?.rest ?? text, directory, title, everyone);
  const original = target === null ? null : await client.chat('GET', await client.conversation(rid, ['messages', target.server], VIEW)).then((r) => r.body as Doc, (e: unknown) => {
    if (deferred(e)) throw e;
    if (uncertain(e)) throw new TeamsError('quote_unread', 429);
    return null;
  });
  const quote = original === null ? null : replyQuote(original, directory);
  const row = quote === null || original === null ? null : quotedRow(original);
  const properties = { ...body.properties, ...(row === null ? {} : { qtdMsgs: JSON.stringify([row]) }) };
  return { ...body, content: client.expandEmojis((quote ?? '') + body.content), ...(Object.keys(properties).length > 0 ? { properties } : {}) };
}

/** Posts a message, making first a one-to-one chat nobody wrote in yet, which
 *  Teams answers 404 for; answers the message's server id when Teams gives it. */
export async function postMessage(client: TeamsClient, rid: string, threadId: string | null, message: Doc): Promise<string | null> {
  const url = await client.conversation(threadTarget(rid, threadId), ['messages']);
  const send = async () => {
    const { body, location } = await client.chat('POST', url, message);
    const id = int(body, 'OriginalArrivalTime');
    return id !== null ? String(id) : /\/(\d+)$/.exec(location ?? '')?.[1] ?? null;
  };
  try {
    return await send();
  } catch (e) {
    const thread = threadId === null ? oneOnOneThread(rid) : null;
    if (!(e instanceof TeamsError) || e.status !== 404 || thread === null) throw e;
    // 409: the other person's first message created it meanwhile.
    try { await client.createThread(thread); } catch (created) {
      if (!(created instanceof TeamsError) || created.status !== 409) throw created;
    }
    return send();
  }
}

/** How often a message is sent again after its answer was lost and Teams shows no trace of it. */
const LOST_SENDS = 4;

export class TeamsOutbox implements Outbox {
  private readonly store: OutboxStore;
  private readonly client: TeamsClient;
  private readonly directory: TeamsDirectory;
  private readonly me: { id: string; username: string };
  private readonly generateId: () => string;
  private readonly ingest: Ingest;
  private readonly now: () => number;
  private inFlight = false;
  private rerun = false;
  private readonly attempted = new Set<string>();
  private readonly explicitRetries = new Set<string>();
  private readonly startedAt: number;
  private readonly groupChat: (rid: string) => boolean;
  private readonly previewWithin: number;
  private previews: Promise<void> = Promise.resolve();
  private readonly later: Later;
  private readonly lost = new Map<string, number>();
  /** What the last refusal asks to wait before the next pass, in seconds. */
  private asked: number | null = null;

  constructor(options: {
    store: OutboxStore; client: TeamsClient; directory: TeamsDirectory; me: { id: string; username: string }; generateId: () => string; ingest: Ingest; now?: () => number;
    groupChat?: (rid: string) => boolean; previewWithin?: number; online?: () => boolean; retryUnit?: number;
  }) {
    this.store = options.store;
    this.client = options.client;
    this.directory = options.directory;
    this.me = options.me;
    this.generateId = options.generateId;
    this.ingest = options.ingest;
    this.now = options.now ?? (() => Date.now());
    this.startedAt = this.now();
    this.groupChat = options.groupChat ?? (() => false);
    this.previewWithin = options.previewWithin ?? PREVIEW_WITHIN_MS;
    this.later = new Later(() => void this.process().catch(() => {}), options.online, options.retryUnit);
  }

  async send(rid: string, text: string, threadId: string | null = null, localAttachments: string | null = null): Promise<string> {
    const id = this.generateId();
    const optimistic: LocalMessage & { text: string } = {
      id, rid, text, ts: this.now(), authorId: this.me.id, authorName: this.me.username, systemType: null, threadId,
      threadCount: 0, threadLast: null, threadShown: false, editedAt: null, md: null, attachments: localAttachments,
      reactions: null, urls: null, callId: null, encryptedRaw: null, pinned: false, starred: null, updatedAt: 0,
      sentAs: clientMessageId(id),
    };
    await this.store.enqueueMessage(optimistic);
    await this.process();
    return id;
  }

  async process(): Promise<void> {
    if (this.inFlight) { this.rerun = true; return; }
    this.inFlight = true;
    try {
      do {
        this.rerun = false;
        this.asked = null;
        if (!(await this.runPass())) { this.later.again(this.asked); return; }
      } while (this.rerun);
      this.later.done();
    } finally {
      this.inFlight = false;
    }
  }

  async discard(id: string): Promise<void> {
    await this.store.deleteOutbox(id);
    await this.store.deleteOptimisticMessage(id);
  }

  async retry(id: string): Promise<void> {
    await this.store.rearm(id);
    this.explicitRetries.add(id);
    await this.process();
  }

  private async runPass(): Promise<boolean> {
    for (const row of await this.store.listToSend()) {
      const marker = clientMessageId(row.id);
      const explicit = this.explicitRetries.delete(row.id);
      if (explicit || this.attempted.has(row.id) || row.createdAt < this.startedAt) {
        const found = await this.findMine(row, marker);
        if (found === UNKNOWN) return false;
        if (found === AMBIGUOUS && !explicit) { await this.store.markFailed(row.id, DELIVERY_UNCERTAIN); continue; }
        if (found !== null && found !== AMBIGUOUS) { await this.delivered(row.id, row.rid, found); continue; }
      }
      this.attempted.add(row.id);
      let cardAttached = false;
      let accepted: string | null = null;
      let failed = false;
      try {
        const post = outgoingPost(row.rid, row.threadId, row.text);
        const message: Doc = {
          ...await composeWithQuote(this.client, this.directory, row.rid, post?.body ?? row.text, this.groupChat(row.rid) ? row.rid : null, post?.title), messagetype: 'RichText/Html', contenttype: 'text', clientmessageid: marker,
          imdisplayname: this.directory.shown(this.me.id),
        };
        const text = post?.body ?? row.text;
        const link = firstLink(replyTarget(row.rid, text)?.rest ?? text);
        if (link && youtubeId(link) && this.client.youtubeCard) {
          let timer: ReturnType<typeof setTimeout> | undefined;
          try {
            const late = new Promise<null>(resolve => { timer = setTimeout(() => resolve(null), 2000); });
            const card = await Promise.race([this.client.youtubeCard(row.rid, link, this.directory.shown(this.me.id)), late]);
            if (card) {
              const cardClientId = 'app-preview-card-ps' + endpointId().replaceAll('-', '');
              message.properties = { ...(message.properties as Doc), cards: JSON.stringify([{ ...card, cardClientId }]),
                links: JSON.stringify([{ '@type': 'http://schema.skype.com/HyperLink', itemid: '0', url: link, previewenabled: false }]) };
              message.content = String(message.content) + cardSpan(cardClientId);
              cardAttached = true;
            }
          } catch { /* use the regular preview */ } finally { clearTimeout(timer); }
        }
        accepted = await postMessage(this.client, row.rid, row.threadId, message);
      } catch (e) {
        if (deferred(e)) { this.asked = (e as TeamsError).retryAfter; return false; }
        failed = true;
        if (!uncertain(e)) {
          await this.store.markFailed(row.id, `Teams refused the message (${(e as TeamsError).status}).`);
          continue;
        }
      }
      const found = await this.findMine(row, marker);
      const shown = found !== UNKNOWN && found !== AMBIGUOUS && found !== null;
      if (shown) await this.delivered(row.id, row.rid, found);
      else if (accepted !== null) await this.accepted(row, accepted, marker);
      else if (found === UNKNOWN) return false;
      else if (failed && found === null && this.lostAgain(row.id)) return false;
      else { this.lost.delete(row.id); await this.store.markFailed(row.id, DELIVERY_UNCERTAIN); continue; }
      const server = shown ? str(found, 'id') : accepted;
      if (server !== null && !cardAttached) {
        const body = outgoingPost(row.rid, row.threadId, row.text)?.body ?? row.text;
        this.attachPreview(row.rid, server, replyTarget(row.rid, body)?.rest ?? body);
      }
    }
    return true;
  }

  private lostAgain(id: string): boolean {
    const sends = (this.lost.get(id) ?? 0) + 1;
    this.lost.set(id, sends);
    return sends < LOST_SENDS;
  }

  /** Settles once every preview started so far is written or given up. */
  previewsSettled(): Promise<void> {
    return this.previews;
  }

  /** Writes the first public link's preview on the sent message, as Teams'
   *  own clients do, given up after `previewWithin` ms or on any refusal. */
  private attachPreview(rid: string, server: string, text: string): void {
    const url = firstLink(text);
    if (url === null) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<null>((resolve) => { timer = setTimeout(() => resolve(null), this.previewWithin); });
    const work = Promise.race([this.describe(url).catch(() => null), late]).then(async (entry) => {
      clearTimeout(timer);
      if (entry === null) return;
      const target = await this.client.conversation(rid, ['messages', server, 'properties'], 'name=links');
      await this.client.chat('PUT', target, { links: JSON.stringify([entry]) });
    }).catch(() => {});
    this.previews = this.previews.then(() => work);
  }

  private async describe(url: string): Promise<Doc | null> {
    const ams = await this.client.ams();
    if (ams === null) return null;
    const id = youtubeId(url);
    const video = id === null ? null : youtubeVideo(id, await this.client.youtubeOembed(url).catch(() => null));
    const entry = video === null ? null : youtubeEntry(url, video, ams);
    return entry ?? linkEntry(url, await this.client.urlInfo(url));
  }

  private async delivered(localId: string, rid: string, message: Doc): Promise<void> {
    await this.ingest({ ...message, __rid: rid });
    await this.store.deleteOutbox(localId);
    await this.store.deleteOptimisticMessage(localId);
    this.attempted.delete(localId);
    this.lost.delete(localId);
  }

  /** Teams took the message as `server` and cannot show it yet: the row becomes
   *  that message, which Teams' own copy overwrites when it comes. */
  private async accepted(row: OutboxRow, server: string, marker: string): Promise<void> {
    await this.store.deleteOutbox(row.id);
    await this.store.deleteOptimisticMessage(row.id);
    await this.store.upsertMessage({
      id: `${row.rid}/${server}`, rid: row.rid, text: row.text, ts: Number(server), authorId: this.me.id, authorName: this.me.username,
      systemType: null, threadId: row.threadId, threadCount: 0, threadLast: null, threadShown: false, editedAt: null, md: null, attachments: null,
      reactions: null, urls: null, callId: null, encryptedRaw: null, pinned: false, starred: null, updatedAt: 1, sentAs: marker,
    });
    this.attempted.delete(row.id);
  }

  /** Only the row's own client id, from me, proves a delivery. Looked for since
   *  the row was queued, then in the newest page whatever its age: this device's
   *  clock may run ahead of Teams' by more than `CLOCK_SKEW_MS`. A chat Teams
   *  does not know (404) holds no message. */
  private async findMine(row: OutboxRow, marker: string): Promise<Doc | typeof UNKNOWN | typeof AMBIGUOUS | null> {
    const page = async (since: number) => {
      const body = (await this.client.chat('GET', await this.client.conversation(row.rid, ['messages'], `${VIEW}&pageSize=${CHECK_DEPTH}&startTime=${since}`))).body;
      const messages = Array.isArray(body.messages) ? (body.messages as Doc[]) : [];
      const mine = messages.find((m) => str(m, 'clientmessageid') === marker && mriOf(str(m, 'from') ?? '') === this.me.id);
      return { mine, full: messages.length >= CHECK_DEPTH };
    };
    try {
      const { mine, full } = await page(Math.max(0, row.createdAt - CLOCK_SKEW_MS));
      return mine ?? (await page(0)).mine ?? (full ? AMBIGUOUS : null);
    } catch (e) {
      if (e instanceof TeamsError && e.status === 404) return null;
      if (uncertain(e) || deferred(e)) {
        this.asked = e instanceof TeamsError ? e.retryAfter : null;
        return UNKNOWN;
      }
      return AMBIGUOUS;
    }
  }
}

/** How long a message just sent may stay unknown to the service's reads. */
const SETTLING_MS = 60_000;

/** Edit, delete, react and mark read; the rest of the action surface is refused. */
export class TeamsMessageActions {
  private readonly client: TeamsClient;
  private readonly ingest: Ingest;
  private readonly marked = new Map<string, number>();

  private readonly directory: TeamsDirectory;

  private readonly groupChat: (rid: string) => boolean;

  /** Every message Teams holds for a send shown once. */
  private readonly copies: (id: string) => Promise<string[]>;

  constructor(client: TeamsClient, ingest: Ingest, directory = new TeamsDirectory(), groupChat: (rid: string) => boolean = () => false,
    copies: (id: string) => Promise<string[]> = async (id) => [id]) {
    this.groupChat = groupChat;
    this.copies = copies;
    this.directory = directory;
    this.client = client;
    this.ingest = ingest;
  }

  private async refresh(rid: string, server: string): Promise<void> {
    try {
      const body = (await this.client.chat('GET', await this.client.conversation(rid, ['messages', server], VIEW))).body;
      await this.ingest({ ...body, __rid: rid });
    } catch {
      /* the live feed or the next catch-up brings the change */
    }
  }

  async edit(rid: string, mid: string, text: string): Promise<void> {
    const target = splitId(mid);
    if (!target) throw new TeamsError('message_id');
    for (const copy of await this.copies(mid)) await this.editOne(rid, copy, text);
    await this.refresh(rid, target.server);
  }

  private async editOne(rid: string, mid: string, text: string): Promise<void> {
    const target = splitId(mid);
    if (!target) throw new TeamsError('message_id');
    const url = await this.client.conversation(rid, ['messages', target.server]);
    const read = async () => (await this.client.chat('GET', await this.client.conversation(rid, ['messages', target.server], VIEW))).body;
    const current = await read().catch(async (e: unknown) => {
      if (!(e instanceof TeamsError) || e.status !== 404 || Date.now() - Number(target.server) >= SETTLING_MS) throw e;
      await new Promise((resolve) => setTimeout(resolve, 500));
      return read();
    });
    learnMentioned(current, this.directory);
    const post = outgoingPost(rid, null, text);
    const body = composeEdit(current, post?.title, post?.body ?? text, this.directory, this.groupChat(rid) ? rid : null);
    await this.client.chat('PUT', url, { ...body, content: this.client.expandEmojis(String(body.content)) });
  }

  async delete(rid: string, mid: string): Promise<void> {
    for (const copy of await this.copies(mid)) {
      const target = splitId(copy);
      if (!target) throw new TeamsError('message_id');
      await this.client.chat('DELETE', await this.client.conversation(rid, ['messages', target.server]));
    }
  }

  async react(rid: string, mid: string, emoji: string, put: boolean): Promise<void> {
    const target = splitId(mid);
    if (!target) throw new TeamsError('message_id');
    const code = emoji.replace(/^:|:$/g, '');
    const current = await this.client.chat('GET', await this.client.conversation(rid, ['messages', target.server], VIEW)).then((r) => r.body, (e: unknown) => {
      if (e instanceof TeamsError && e.status === 404) return null;
      throw e;
    });
    const keys = reactionChange(current, code, reactionKey(code) ?? this.client.customReaction(code) ?? null, this.client.me, put);
    if (keys === null) throw new TeamsError('reaction_not_supported');
    const url = await this.client.conversation(rid, ['messages', target.server, 'properties'], 'name=emotions');
    for (const key of keys) {
      await this.client.chat(put ? 'PUT' : 'DELETE', url, { emotions: put ? { key, value: Date.now() } : { key } });
    }
    await this.refresh(rid, target.server);
  }

  /** Pins or unpins a channel post, then re-reads it so its `pinned` property
   *  (and our flag) refreshes. `team` is the channel's parent team id. */
  async setPinned(team: string, rid: string, mid: string, on: boolean): Promise<void> {
    const target = splitId(mid);
    if (!target) throw new TeamsError('message_id');
    await this.client.setPinned(team, rid, target.server, on);
    await this.refresh(rid, target.server);
  }

  /** Moves my read horizon to the newer of `newest` and `listed` (the
   *  aggregator's last message id), never back, and clears Teams' "Mark as
   *  unread", a bookmark the horizon does not clear; answers the id marked. */
  async markRead(rid: string, newest: string | null, listed: number | null = null, entry: Doc | null = null): Promise<number | null> {
    const live = newest === null ? null : int({ id: splitId(newest)?.server }, 'id');
    const server = live === null ? listed : listed === null ? live : Math.max(live, listed);
    const before = this.marked.get(rid) ?? 0;
    if (server === null || (before >= server && !unreadAgain(entry, before))) return null;
    const url = await this.client.conversation(rid, ['properties'], 'name=consumptionhorizon');
    await this.client.chat('PUT', url, { consumptionhorizon: `${server};${Date.now()};${server}` });
    if (markedUnread(entry)) {
      const bookmark = await this.client.conversation(rid, ['properties'], 'name=consumptionHorizonBookmark');
      await this.client.chat('PUT', bookmark, { consumptionHorizonBookmark: `0;${Date.now()};0` });
    }
    this.marked.set(rid, server);
    return server;
  }
}
