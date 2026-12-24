/**
 * Loading Slack messages: a room's pages, a range, one message, a thread.
 * Slack bounds history by exact `ts`, while the screen hands a millisecond
 * bound. The exact `ts` of every message read is indexed by millisecond so
 * the bound turns back into the oldest exact one; a miss (a bound read from
 * the database after a restart) asks for everything up to the end of that
 * millisecond, inclusive, and the upserts drop what is already there.
 */

import type { SyncEngine } from '@rocket-vibe/provider-api/sync';
import type { SlackArgs, SlackClient } from './client.ts';
import { compareTimestamp, isTimestamp, latestOfMs, oldestOfMs, SlackError, timestampMs } from './client.ts';
import type { SlackDirectory } from './directory.ts';
import { isTombstone, messageId, parseMessageId, SlackTranslator } from './translator.ts';

type Doc = Record<string, unknown>;
type Track = 'none' | 'stretch' | 'present';
/** A page and what it proves: `stored`, the ids cached before it was asked for, and its own newest bound. */
type Reading = { stored: readonly string[]; limited: boolean; until?: { ts: string; included: boolean } };

export const SLACK_HISTORY_PAGE = 50;
const THREAD_PAGE = 200;
const EXPORT_PAGE = 200;

export class SlackHistory {
  private readonly client: SlackClient;
  private readonly directory: SlackDirectory;
  /** Per room: millisecond to the oldest exact `ts` read at it. */
  private readonly index = new Map<string, Map<number, string>>();
  /** Per room: the newest exact `ts` read. */
  private readonly newest = new Map<string, string>();

  constructor(client: SlackClient, directory: SlackDirectory) {
    this.client = client;
    this.directory = directory;
  }

  /**
   * Messages stamped with their channel, their people known to the directory.
   * `track`: the page's `ts` may serve as bounds, `present` when it reaches
   * the room's newest message; never a thread's or a lone message's.
   */
  async prepare(rid: string, raw: readonly Doc[], track: Track = 'none'): Promise<Doc[]> {
    const messages = raw.filter((m) => isTimestamp(m.ts)).map((m) => ({ ...m, channel: rid }));
    if (track !== 'none') this.remember(rid, messages, track === 'present');
    await this.directory.resolve(SlackTranslator.names(messages));
    return messages;
  }

  async history(rid: string, args: SlackArgs, track: Track = 'none', next: string | null = null): Promise<{ messages: Doc[]; nextCursor: string | null; limited: boolean }> {
    const page = await this.client.page('conversations.history', { channel: rid, limit: SLACK_HISTORY_PAGE, ...args }, 'messages', next);
    return { messages: await this.prepare(rid, page.items, track), nextCursor: page.nextCursor, limited: page.limited };
  }

  async loadHistory(engine: SyncEngine, rid: string, latest?: string): Promise<{ oldest: number | null }> {
    const bound = latest === undefined ? NaN : Date.parse(latest);
    const exact = Number.isNaN(bound) ? null : this.exactAt(rid, bound);
    const args: SlackArgs = Number.isNaN(bound) ? {} : exact !== null ? { latest: exact } : { latest: latestOfMs(bound), inclusive: true };
    const stored = await this.stored(engine, rid, null);
    const { messages, limited } = await this.history(rid, args, Number.isNaN(bound) ? 'present' : 'stretch');
    const until = typeof args.latest === 'string' ? { ts: args.latest, included: args.inclusive === true } : undefined;
    await this.replace(engine, rid, messages, { stored, limited, until });
    return { oldest: oldestOf(messages) };
  }

  /** The ids cached for a room's timeline or, with `threadId`, for that thread's replies. */
  async stored(engine: SyncEngine, rid: string, threadId: string | null): Promise<readonly string[]> {
    return (await engine.syncStore.confirmedIds?.(rid, threadId)) ?? [];
  }

  /**
   * Writes a page, and drops what it shows deleted while nobody listened: its
   * tombstones, and the ids cached before it was asked for that it spans and
   * no longer holds. A page Slack cut short proves nothing.
   */
  async replace(engine: SyncEngine, rid: string, messages: Doc[], { stored, limited, until }: Reading): Promise<void> {
    const gone = messages.filter(isTombstone).map((m) => messageId(rid, String(m.ts)));
    const held = messages.map((m) => String(m.ts));
    if (!limited && held.length > 0) {
      const oldest = held.reduce((a, b) => (compareTimestamp(b, a) < 0 ? b : a));
      const there = new Set(held);
      const within = (ts: string) => {
        if (compareTimestamp(ts, oldest) < 0) return false;
        const end = until === undefined ? -1 : compareTimestamp(ts, until.ts);
        return end < 0 || (end === 0 && until?.included === true);
      };
      for (const id of stored) {
        const at = parseMessageId(id);
        if (at !== null && at.channel === rid && within(at.ts) && !there.has(at.ts)) gone.push(id);
      }
    }
    if (gone.length > 0) {
      await engine.syncStore.transaction(async (tx) => {
        for (const id of gone) await tx.deleteMessage(id);
      });
    }
    await engine.ingestMessages(messages);
  }

  /** The room is cached up to the newest of these messages: the next catch-up reads from there. */
  reached(rid: string, messages: readonly Doc[]): void {
    this.remember(rid, messages, true);
  }

  /** The newest page of `[oldest, latest]`, bounds included, not ingested. */
  async range(rid: string, latest: number | null, oldest: number | null): Promise<Doc[]> {
    return (await this.history(rid, {
      ...(latest === null ? {} : { latest: latestOfMs(latest) }),
      ...(oldest === null ? {} : { oldest: oldestOfMs(oldest) }),
      inclusive: true,
    })).messages;
  }

  /**
   * A page of the whole history for the chat export, newest first, with the
   * replies of every thread it opens; `next` null at the channel's first message.
   */
  async exportPage(rid: string, cursor: string | null): Promise<{ messages: Doc[]; next: string | null }> {
    const page = await this.client.page('conversations.history', { channel: rid, limit: EXPORT_PAGE }, 'messages', cursor);
    const replies: Doc[] = [];
    for (const root of page.items) {
      if (!isTimestamp(root.ts) || typeof root.reply_count !== 'number' || root.reply_count <= 0) continue;
      const seen = new Set<string>();
      let next: string | null = null;
      do {
        const thread = await this.client.page('conversations.replies', { channel: rid, ts: root.ts, limit: THREAD_PAGE }, 'messages', next);
        replies.push(...thread.items.filter((m) => m.ts !== root.ts));
        if (thread.nextCursor !== null && seen.has(thread.nextCursor)) throw new SlackError('pagination_loop');
        next = thread.nextCursor;
        if (next !== null) seen.add(next);
      } while (next !== null);
    }
    return { messages: await this.prepare(rid, [...page.items, ...replies]), next: page.nextCursor };
  }

  async fetch(id: string): Promise<Doc | null> {
    const target = parseMessageId(id);
    if (target === null) return null;
    try {
      const { messages } = await this.history(target.channel, { latest: target.ts, inclusive: true, limit: 1 });
      return messages.find((m) => m.ts === target.ts) ?? null;
    } catch (e) {
      if (e instanceof SlackError && (e.code === 'channel_not_found' || e.code === 'not_in_channel')) return null;
      throw e;
    }
  }

  /** One message, a thread reply included: a reply not shown in the room is only in its thread. */
  async fetchAny(id: string): Promise<Doc | null> {
    const found = await this.fetch(id);
    const target = parseMessageId(id);
    if (found !== null || target === null) return found;
    try {
      const page = await this.client.page('conversations.replies', { channel: target.channel, ts: target.ts, oldest: target.ts, latest: target.ts, inclusive: true, limit: 2 }, 'messages');
      const reply = page.items.find((m) => m.ts === target.ts);
      return reply === undefined ? null : (await this.prepare(target.channel, [reply]))[0] ?? null;
    } catch (e) {
      if (e instanceof SlackError && (e.code === 'channel_not_found' || e.code === 'not_in_channel' || e.code === 'thread_not_found')) return null;
      throw e;
    }
  }

  /** The whole thread; Slack repeats the root at the head of every page, kept once. */
  async loadThread(engine: SyncEngine, threadId: string, isDiscarded: () => boolean): Promise<void> {
    const target = parseMessageId(threadId);
    if (target === null) return;
    const stored = await this.stored(engine, target.channel, threadId);
    let limited = false;
    const byTs = new Map<string, Doc>();
    const seen = new Set<string>();
    let next: string | null = null;
    do {
      const page = await this.client.page('conversations.replies', { channel: target.channel, ts: target.ts, limit: THREAD_PAGE }, 'messages', next);
      if (isDiscarded()) return;
      for (const m of page.items) if (isTimestamp(m.ts)) byTs.set(m.ts, m);
      if (page.nextCursor !== null && seen.has(page.nextCursor)) throw new SlackError('pagination_loop');
      next = page.nextCursor;
      limited ||= page.limited;
      if (next !== null) seen.add(next);
    } while (next !== null);
    const messages = await this.prepare(target.channel, [...byTs.values()]);
    if (isDiscarded()) return;
    await this.replace(engine, target.channel, messages, { stored, limited });
  }

  newestTs(rid: string): string | null {
    return this.newest.get(rid) ?? null;
  }

  private exactAt(rid: string, ms: number): string | null {
    return this.index.get(rid)?.get(ms) ?? null;
  }

  private remember(rid: string, messages: readonly Doc[], present: boolean): void {
    let byMs = this.index.get(rid);
    if (byMs === undefined) {
      byMs = new Map();
      this.index.set(rid, byMs);
    }
    for (const m of messages) {
      const ts = m.ts as string;
      const ms = timestampMs(ts);
      const known = byMs.get(ms);
      if (known === undefined || compareTimestamp(ts, known) < 0) byMs.set(ms, ts);
      const newest = this.newest.get(rid);
      if (newest === undefined ? present : compareTimestamp(ts, newest) > 0) this.newest.set(rid, ts);
    }
  }
}

function oldestOf(messages: readonly Doc[]): number | null {
  let oldest: number | null = null;
  for (const m of messages) {
    const ms = timestampMs(m.ts as string);
    if (oldest === null || ms < oldest) oldest = ms;
  }
  return oldest;
}
