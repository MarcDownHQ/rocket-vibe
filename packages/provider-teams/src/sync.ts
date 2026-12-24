/**
 * Teams into the store: the aggregator's chats and channels with their read
 * state, and each conversation's history, newest page first, older pages
 * reached through the backward link the service hands out. Documents reach
 * the engine raw, tagged with their conversation (`__rid`) or team
 * (`__team`); `TeamsTranslator` reads them. Mirrors
 * `apps/desktop/crates/rv-core/src/teams/sync.rs`.
 */

import type { DdpEvent } from '@rocket-vibe/provider-api/ddp';
import type { LocalMessage, LocalRoom, LocalSubscription } from '@rocket-vibe/provider-api/rows';
import type { HistoryMessage, Translation, Translator } from '@rocket-vibe/provider-api/provider';
import type { Store, SyncEngine } from '@rocket-vibe/provider-api/sync';
import { TeamsError } from './auth.ts';
import type { TeamsClient } from './client.ts';
import {
  groupMembers, groupThread, newGroupChat, rosterMatches, sameGroup, suggestedGroups,
  TeamsDirectory, HIDE_TIMES, applyState, catchUpListed, nameless, chatRoom, channelRoom, conversationOf, deleted, int, keepNewerLast, lastId, listedChat, messageId, readUpTo, rootOf, splitId, str, subject, toMessage, toSubscription, unknownPeople,
} from './translate.ts';

type Doc = Record<string, unknown>;
export const TEAMS_HISTORY_PAGE = 50;
const EXPORT_PAGE = 200;
const VIEW = 'view=msnp24Equivalent%7CsupportsMessageProperties';
const OLDER_PAGES = 20;
const PREVIEW_LOOKBACK = 20;
const PROFILE_BATCH = 50;
const EMPTY_PAGES = 10;
const THREAD_PAGES = 10;
const NAMELESS_READ = 40;
const NAMELESS_AT_ONCE = 8;
const PREVIEWED = new Set(['Text', 'RichText/Html', 'RichText']);
/** The collection live Trouter events arrive under; `eventKey` is the resource type. */
export const TEAMS_EVENTS = 'teams';

type Team = { id: string; name: string };

function revealedChat(chat: Doc): Doc {
  const shown = { ...chat };
  for (const key of ['hidden', 'isConversationDeleted', ...HIDE_TIMES]) delete shown[key];
  return shown;
}

/** Each room's aggregator entry and team, to rebuild its row when a message arrives. */
export class TeamsRooms {
  readonly entries = new Map<string, { entry: Doc; team: Team | null }>();
  /** One-to-one chats opened here before their first message: no list has them yet. */
  readonly pending = new Map<string, Doc>();
  /** Chats Teams marks hidden that were opened here: listed again for this session. */
  readonly revealed = new Set<string>();

  private readonly suggested = new Map<string, string>();

  rememberGroups(results: Doc, me: string): void {
    for (const [members, id] of suggestedGroups(results, me)) this.suggested.set(members, id);
  }

  private async existingGroup(client: TeamsClient, wanted: string): Promise<string | null> {
    const candidates = new Set<string>();
    const suggested = this.suggested.get(wanted);
    if (suggested) candidates.add(suggested);
    const local = [...this.entries].filter(([, { entry, team }]) => !team && sameGroup(entry, wanted));
    local.sort(([, a], [, b]) => (lastId(b.entry) ?? 0) - (lastId(a.entry) ?? 0));
    for (const [rid] of local) candidates.add(rid);
    for (const rid of candidates) {
      try {
        const roster = await client.roster(rid);
        if (!Array.isArray(roster.members)) throw new TeamsError('group_chat_missing_roster');
        if (rosterMatches(roster, rid, wanted)) return rid;
      } catch (e) {
        if (!(e instanceof TeamsError) || e.status !== 404) throw e;
      }
    }
    return null;
  }

  async openGroup(client: TeamsClient, me: string, others: string[]): Promise<{ rid: string; chat: Doc }> {
    const wanted = groupMembers([me, ...others]);
    if (!wanted) throw new TeamsError('group_chat_unknown_person');
    const rid = await this.existingGroup(client, wanted) ?? await client.createGroupChat(groupThread(me, others));
    this.suggested.set(wanted, rid);
    const chat = this.reveal(rid)?.entry ?? newGroupChat(rid, me, others, Date.now());
    this.revealed.add(rid);
    this.open(chat);
    return { rid, chat };
  }

  /** A known chat opened here: listed again if Teams hid it. */
  reveal(rid: string): { entry: Doc; team: Team | null } | null {
    const known = this.entries.get(rid);
    if (!known) return null;
    this.revealed.add(rid);
    known.entry = revealedChat(known.entry);
    return known;
  }

  /** Files a chat opened here, kept until a list has it. */
  open(chat: Doc): void {
    const rid = str(chat, 'id');
    if (!rid || this.entries.has(rid)) return;
    this.entries.set(rid, { entry: chat, team: null });
    this.pending.set(rid, chat);
  }

  /** The room's entry updated with a newly arrived message, as raw documents for the engine. */
  withLast(rid: string, resource: Doc, mine: boolean): Doc | null {
    const known = this.entries.get(rid);
    if (!known || (lastId(known.entry) ?? -Infinity) > (int(resource, 'id') ?? Infinity)) return null;
    const entry: Doc = {
      ...known.entry,
      lastMessage: {
        messageType: resource.messagetype, content: resource.content, from: resource.from,
        imDisplayName: resource.imdisplayname, composeTime: resource.composetime ?? resource.originalarrivaltime, id: resource.id,
        subject: subject(resource),
      },
      isRead: mine, isMessageRead: mine, isLastMessageFromMe: mine,
    };
    this.entries.set(rid, { entry, team: known.team });
    return { ...entry, __team: known.team };
  }

  /** The room's entry with what the chat service's copy of it says. */
  withState(rid: string, conversation: Doc): Doc | null {
    const known = this.entries.get(rid);
    if (!known) return null;
    const entry = applyState(known.entry, conversation);
    this.entries.set(rid, { entry, team: known.team });
    return { ...entry, __team: known.team };
  }

  /** The newest message id the room's entry lists, events included. */
  lastId(rid: string): number | null {
    const known = this.entries.get(rid);
    return known ? lastId(known.entry) : null;
  }

  /** The room's entry read up to `id`, as a raw document for the engine. */
  readUpTo(rid: string, id: number): Doc | null {
    const known = this.entries.get(rid);
    if (!known) return null;
    const entry = readUpTo(known.entry, id);
    this.entries.set(rid, { entry, team: known.team });
    return { ...entry, __team: known.team };
  }

  /** Whether a message is the one the room's entry previews. */
  isPreview(rid: string, resource: Doc): boolean {
    const shown = int((this.entries.get(rid)?.entry as Doc | undefined)?.lastMessage, 'id');
    return shown !== null && shown === int(resource, 'id');
  }

  /** The room's entry previewing `resource` instead (an empty text for none), at the time it showed. */
  withPreview(rid: string, resource: Doc | null): Doc | null {
    const known = this.entries.get(rid);
    if (!known) return null;
    const composeTime = ((known.entry.lastMessage ?? {}) as Doc).composeTime ?? null;
    const lastMessage = resource
      ? { messageType: resource.messagetype, content: resource.content, from: resource.from, imDisplayName: resource.imdisplayname, composeTime, id: resource.id, subject: subject(resource) }
      : { messageType: 'Text', content: '', composeTime };
    const entry: Doc = { ...known.entry, lastMessage };
    this.entries.set(rid, { entry, team: known.team });
    return { ...entry, __team: known.team };
  }
}

/** The live event naming a post whose reply count moved. */
export const THREAD_COUNTERS = 'thread';

/** Each channel post's replies seen, for the count and last reply time the
 *  post shows: Teams sends no reply count. */
export class TeamsThreads {
  private readonly replies = new Map<string, Map<string, number>>();

  /** Notes a reply under its post; answers the post. */
  note(message: LocalMessage): string | null {
    if (message.threadId === null) return null;
    const replies = this.replies.get(message.threadId) ?? new Map<string, number>();
    replies.set(message.id, message.ts);
    this.replies.set(message.threadId, replies);
    return message.threadId;
  }

  /** Forgets a deleted reply; answers the post it was under. */
  drop(id: string): string | null {
    for (const [root, replies] of this.replies) {
      if (replies.delete(id)) return root;
    }
    return null;
  }

  counters(root: string): { count: number; last: number | null } {
    const replies = [...(this.replies.get(root)?.values() ?? [])];
    return { count: replies.length, last: replies.length > 0 ? Math.max(...replies) : null };
  }

  /** A post as shown: its replies counted. */
  counted(message: LocalMessage): LocalMessage {
    if (message.threadId !== null || !this.replies.has(message.id)) return message;
    const { count, last } = this.counters(message.id);
    return { ...message, threadCount: count, threadLast: last };
  }
}

/** Messages as the chat export reads them, a deleted one kept as such. */
export function historyMessages(translator: Translator, docs: readonly Doc[]): HistoryMessage[] {
  return docs.flatMap((raw) => {
    const gone = deleted(raw);
    const message = translator.toMessage(gone ? { ...raw, properties: { ...(raw.properties as Doc | undefined), deletetime: 0 } } : raw);
    return message === null ? [] : [{ ...message, deleted: gone }];
  });
}

export class TeamsTranslator implements Translator {
  private readonly directory: TeamsDirectory;
  private readonly me: string;
  private readonly threads: TeamsThreads;

  constructor(directory: TeamsDirectory, me: string, threads: TeamsThreads = new TeamsThreads()) {
    this.directory = directory;
    this.me = me;
    this.threads = threads;
  }

  toMessage(raw: Doc): LocalMessage | null {
    const rid = str(raw, '__rid') ?? conversationOf(raw);
    const message = rid ? toMessage(rid, raw, this.directory) : null;
    if (message === null) return null;
    if (message.authorId === this.me) message.sentAs = str(raw, 'clientmessageid') || null;
    this.threads.note(message);
    return this.threads.counted(message);
  }

  toRoom(raw: Doc): LocalRoom | null {
    const team = raw.__team as Team | null | undefined;
    return team ? channelRoom(raw, team.name, this.directory) : chatRoom(this.me, raw, this.directory);
  }

  toSubscription(raw: Doc): LocalSubscription | null {
    const rid = str(raw, 'id');
    return rid ? toSubscription(rid, raw, this.me, (raw.__team as Team | null | undefined) ?? null) : null;
  }

  translateEvent(event: DdpEvent): Translation {
    if (event.collection !== TEAMS_EVENTS) return { kind: 'ignore' };
    const resource = (event.args[0] ?? {}) as Doc;
    switch (event.eventKey) {
      case 'room': {
        const room = this.toRoom(resource);
        return room ? { kind: 'change', change: { type: 'room', doc: room } } : { kind: 'ignore' };
      }
      case 'subscription': {
        const sub = this.toSubscription(resource);
        return sub ? { kind: 'change', change: { type: 'subscription', doc: sub } } : { kind: 'ignore' };
      }
      case 'NewMessage':
      case 'MessageUpdate': {
        const rid = conversationOf(resource), id = str(resource, 'id');
        if (rid && id && deleted(resource)) {
          this.threads.drop(messageId(rid, id));
          return { kind: 'change', change: { type: 'message-deleted', id: messageId(rid, id) } };
        }
        const message = this.toMessage(resource);
        return message ? { kind: 'change', change: { type: 'message', doc: message } } : { kind: 'silence' };
      }
      case THREAD_COUNTERS: {
        const root = str(resource, 'id');
        return root ? { kind: 'change', change: { type: 'thread-counters', id: root, ...this.threads.counters(root) } } : { kind: 'ignore' };
      }
      default:
        return { kind: 'silence' };
    }
  }
}

const ids = (messages: readonly Doc[]) => messages.map((m) => int(m, 'id')).filter((n): n is number => n !== null);

/** How far back a page listed by last change reaches: its oldest change. */
function reach(messages: readonly Doc[]): number | null {
  const changes = messages.map((m) => Math.max(int(m, 'version') ?? 0, int(m, 'id') ?? 0)).filter((at) => at > 0);
  return changes.length > 0 ? Math.min(...changes) : null;
}

/** The oldest of `rows` in place on their page: an old message listed for its
 *  edit lies before it and does not count, unless it is all there is. */
function reachedAt(page: readonly Doc[], rows: readonly Doc[]): number | null {
  const all = ids(rows), floor = reach(page) ?? 0;
  const placed = all.filter((id) => id >= floor);
  return all.length === 0 ? null : Math.min(...(placed.length > 0 ? placed : all));
}

export class TeamsSync {
  /** The backward link past the oldest page read per room; null at its first message. */
  private readonly older = new Map<string, string | null>();
  /** The newest message pushed per room with nothing missed before it. */
  private readonly live = new Map<string, number>();
  /** The members read of the untitled groups no list names anybody of. */
  private readonly groupPeople = new Map<string, Doc[]>();
  private readonly client: TeamsClient;
  private readonly rooms: TeamsRooms;
  private readonly threads: TeamsThreads;
  private readonly directory: TeamsDirectory | null;
  private readonly me: string;
  /** Whether stored rows showing people by id were named this session. */
  private namedStored = false;

  constructor(client: TeamsClient, rooms: TeamsRooms, threads: TeamsThreads = new TeamsThreads(), directory: TeamsDirectory | null = null, me = '') {
    this.client = client;
    this.rooms = rooms;
    this.threads = threads;
    this.directory = directory;
    this.me = me;
  }

  /** Every chat and channel, raw, tagged with its team: the aggregator's
   *  snapshot, and the chats only the chat service's own list holds (best
   *  effort), the unknown people of every chat named from their profiles.
   *  `complete` is false when that list was refused or cut: the rooms known
   *  before stay, and none may be taken for gone. */
  private async entries(): Promise<{ docs: Doc[]; complete: boolean }> {
    const snapshot = await this.client.snapshot();
    const { rows: listed, complete } = await this.client.conversations().catch(() => ({ rows: [] as Doc[], complete: false }));
    const out: Doc[] = [];
    const held = new Map(this.rooms.entries);
    const fresh = (rid: string, listed: Doc): Doc => {
      const before = held.get(rid);
      return before ? keepNewerLast(before.entry, listed) : listed;
    };
    this.rooms.entries.clear();
    const chats = listed.map(listedChat).filter((chat): chat is Doc => chat !== null);
    const serviced = new Map(chats.map((chat) => [str(chat, 'id'), chat]));
    for (const raw of Array.isArray(snapshot.chats) ? (snapshot.chats as Doc[]) : []) {
      const rid = str(raw, 'id');
      if (!rid) continue;
      const copy = serviced.get(rid);
      const chat = fresh(rid, copy ? catchUpListed(raw, copy) : raw);
      this.rooms.entries.set(rid, { entry: chat, team: null });
      out.push({ ...chat, __team: null });
    }
    for (const team of Array.isArray(snapshot.teams) ? (snapshot.teams as Doc[]) : []) {
      const id = str(team, 'id'), name = str(team, 'displayName');
      if (!id || !name) continue;
      for (const raw of Array.isArray(team.channels) ? (team.channels as Doc[]) : []) {
        const rid = str(raw, 'id');
        if (!rid) continue;
        const channel = fresh(rid, raw);
        this.rooms.entries.set(rid, { entry: channel, team: { id, name } });
        out.push({ ...channel, __team: { id, name } });
      }
    }
    const unnamed = new Set<string>();
    for (const chat of chats) {
      const rid = str(chat, 'id');
      if (!rid || this.rooms.entries.has(rid)) continue;
      this.rooms.entries.set(rid, { entry: chat, team: null });
      out.push({ ...chat, __team: null });
    }
    for (const [rid, chat] of this.rooms.pending) {
      if (this.rooms.entries.has(rid)) {
        this.rooms.pending.delete(rid);
        continue;
      }
      this.rooms.entries.set(rid, { entry: chat, team: null });
      out.push({ ...chat, __team: null });
    }
    if (!complete) {
      for (const [rid, known] of held) if (!this.rooms.entries.has(rid)) this.rooms.entries.set(rid, known);
    }
    for (const doc of out) {
      if (typeof doc.id === 'string' && this.rooms.revealed.has(doc.id)) {
        for (const key of ['hidden', 'isConversationDeleted', ...HIDE_TIMES]) delete doc[key];
      }
    }
    await this.readNameless(out);
    for (const rid of this.rooms.revealed) this.rooms.reveal(rid);
    for (const chat of out) {
      if (chat.__team !== null) continue;
      const last = chat.lastMessage as Doc | undefined;
      this.directory?.learn({ from: str(last, 'from'), imdisplayname: str(last, 'imDisplayName') });
      for (const m of Array.isArray(chat.members) ? (chat.members as Doc[]) : []) {
        const mri = str(m, 'mri');
        if (mri && mri !== this.me && this.directory?.name(mri) === null) unnamed.add(mri);
      }
    }
    const wanted = [...unnamed];
    for (let i = 0; i < wanted.length; i += PROFILE_BATCH) {
      for (const row of await this.client.profiles(wanted.slice(i, i + PROFILE_BATCH)).catch(() => [] as Doc[])) {
        const mri = str(row, 'mri'), name = str(row, 'displayName');
        if (mri && name) this.directory?.remember(mri, name);
      }
    }
    return { docs: out, complete };
  }

  /** Reads once the members of the untitled groups no list names anybody of,
   *  or they would be called by their thread id. */
  private async readNameless(chats: Doc[]): Promise<void> {
    const groups = chats.filter((chat) => chat.__team === null && nameless(chat));
    const unread = groups.map((chat) => str(chat, 'id')!).filter((rid) => !this.groupPeople.has(rid)).slice(0, NAMELESS_READ);
    for (let i = 0; i < unread.length; i += NAMELESS_AT_ONCE) {
      await Promise.all(unread.slice(i, i + NAMELESS_AT_ONCE).map((rid) => this.readGroupPeople(rid)));
    }
    for (const chat of groups) {
      const rid = str(chat, 'id')!;
      const members = this.groupPeople.get(rid) ?? [];
      if (members.length === 0) continue;
      chat.members = members;
      const known = this.rooms.entries.get(rid);
      if (known) known.entry = { ...known.entry, members };
    }
  }

  private async readGroupPeople(rid: string): Promise<void> {
    try {
      const { members } = await this.client.roster(rid);
      this.groupPeople.set(rid, (Array.isArray(members) ? (members as Doc[]) : []).flatMap((m) => {
        const mri = str(m, 'id');
        return mri === null ? [] : [{ mri }];
      }));
    } catch (e) {
      if (e instanceof TeamsError && (e.status === 403 || e.status === 404)) this.groupPeople.set(rid, []);
    }
  }

  async catchUpGlobal(engine: SyncEngine, isDiscarded: () => boolean): Promise<void> {
    const { docs: entries } = await this.entries();
    if (isDiscarded()) return;
    await engine.ingestRooms(entries);
    await engine.ingestSubscriptions(entries);
  }

  /** Forgets the rooms the list no longer has; a room the last catch-up or a
   *  live message filed stays, the snapshot lagging behind a new chat. A list
   *  refused or cut proves no room gone. */
  async reconcile(engine: SyncEngine, isDiscarded: () => boolean): Promise<void> {
    const kept = [...this.rooms.entries.keys()];
    const { docs: entries, complete } = await this.entries();
    if (isDiscarded() || !complete || entries.length === 0) return;
    const store = engine.syncStore;
    const alive = new Set([...entries.map((e) => str(e, 'id')).filter((id): id is string => id !== null), ...kept]);
    await store.purgeMissingRooms([...alive], await store.listKnownRids());
  }

  private async page(url: string, rid: string): Promise<{ messages: Doc[]; older: string | null }> {
    const body = (await this.client.chat('GET', url)).body;
    const messages = (Array.isArray(body.messages) ? (body.messages as Doc[]) : []).map((m) => ({ ...m, __rid: rid }));
    const older = (body._metadata as Doc | undefined)?.backwardLink;
    return { messages, older: typeof older === 'string' ? older : null };
  }

  private async newestHeld(engine: SyncEngine, rid: string): Promise<number | null> {
    const store = engine.syncStore;
    return store.newestMessageAt ? store.newestMessageAt(rid) : store.lastMessageUpdatedAt(rid);
  }

  /** Learns the start of each call a page ends, among the stored ones too. */
  async learnCalls(rid: string, messages: readonly Doc[], store?: Store | null): Promise<void> {
    const directory = this.directory;
    if (!directory) return;
    directory.learnCalls(messages);
    for (const m of messages) {
      const call = directory.startlessCall(m), at = int(m, 'id');
      if (call === null || at === null) continue;
      const start = splitId((await store?.runningCall?.(rid, at)) ?? '');
      if (start !== null) directory.callStarted(call, start.server);
    }
  }

  /** The page's messages the store does not hold yet. */
  private async fresh(engine: SyncEngine, rid: string, messages: Doc[], bound: number | null = null): Promise<Doc[]> {
    const id = (m: Doc) => messageId(rid, str(m, 'id') ?? '');
    const store = engine.syncStore;
    if (!store.heldMessages) return messages.filter((m) => bound === null || (int(m, 'id') ?? Infinity) < bound);
    const held = new Set(await store.heldMessages(messages.map(id)));
    return messages.filter((m) => !held.has(id(m)));
  }

  /** Names the people a page mentions that the directory does not know yet
   *  (reactors above all), so the page is stored with names, not ids. */
  async namePeople(messages: readonly Doc[], store?: Store): Promise<void> {
    const directory = this.directory;
    if (!directory) return;
    await this.learnNames(unknownPeople(messages, directory, this.me), store);
  }

  /** Names, once a session, the people rows stored earlier still show by id. */
  async nameStoredPeople(store: Store): Promise<void> {
    const directory = this.directory;
    if (!directory || this.namedStored || !store.unnamedPeople) return;
    this.namedStored = true;
    const unnamed = (await store.unnamedPeople()).filter((mri) => mri !== this.me);
    for (const mri of unnamed.filter((m) => directory.name(m) !== null)) await store.renamePerson?.(mri, directory.shown(mri));
    await this.learnNames(unnamed.filter((m) => directory.name(m) === null), store);
  }

  private async learnNames(mris: readonly string[], store?: Store): Promise<void> {
    const directory = this.directory;
    if (!directory) return;
    for (let i = 0; i < mris.length; i += PROFILE_BATCH) {
      for (const row of await this.client.profiles(mris.slice(i, i + PROFILE_BATCH)).catch(() => [] as Doc[])) {
        const mri = str(row, 'mri'), name = str(row, 'displayName');
        if (mri && name) {
          directory.remember(mri, name);
          await store?.renamePerson?.(mri, name);
        }
      }
    }
  }

  /** Stores a page, then sets the reply count of each post a reply of it is under. */
  private async ingest(engine: SyncEngine, rid: string, messages: Doc[]): Promise<void> {
    await this.learnCalls(rid, messages, engine.syncStore);
    await this.nameStoredPeople(engine.syncStore);
    await this.namePeople(messages, engine.syncStore);
    const posts = new Set<string>();
    for (const m of messages) {
      const id = str(m, 'id');
      if (id && deleted(m)) {
        const post = this.threads.drop(messageId(rid, id));
        if (post) posts.add(post);
        await engine.syncStore.deleteMessage(messageId(rid, id));
      }
      const root = id ? rootOf(m, id) : null;
      if (root) posts.add(messageId(rid, root));
    }
    await engine.ingestMessages(messages);
    for (const post of posts) {
      const { count, last } = this.threads.counters(post);
      await engine.syncStore.updateThreadCounters(post, count, last);
    }
  }

  /** The newest page, or the next one before those read. Teams may list by last
   *  change, an old message edited since among the newest: how far a page
   *  reaches is then its oldest change, never its smallest id. */
  async loadHistory(engine: SyncEngine, rid: string, latest?: string): Promise<{ oldest: number | null; movedBack?: boolean }> {
    const newest = await this.client.conversation(rid, ['messages'], `${VIEW}&pageSize=${TEAMS_HISTORY_PAGE}`);
    if (latest === undefined) {
      const { messages, older } = await this.page(newest, rid);
      await this.storeNewest(engine, rid, messages, older);
      return { oldest: reachedAt(messages, messages) };
    }
    const kept = this.older.get(rid);
    if (kept === null) return { oldest: null, movedBack: false };
    let url = kept === undefined ? newest : (await this.client.trusted(kept)) ?? newest;
    for (let n = 0, empty = 0; n < OLDER_PAGES; n++) {
      const { messages, older } = await this.page(url, rid);
      empty = messages.length === 0 ? empty + 1 : 0;
      const link: string | null = empty < EMPTY_PAGES ? await this.client.trusted(older) : null;
      const next = link === url ? null : link;
      const fresh = (await this.fresh(engine, rid, messages, Date.parse(latest))).filter((m) => !deleted(m));
      await this.ingest(engine, rid, messages);
      this.older.set(rid, next);
      if (fresh.length > 0 || next === null) {
        return { oldest: fresh.length > 0 ? reachedAt(messages, fresh) : null, movedBack: fresh.length > 0 || next !== null };
      }
      url = next;
    }
    return { oldest: null, movedBack: true };
  }

  /** Stores the room's newest page. One that starts after the newest message
   *  held leaves a hole no paging would fill: it then replaces them. */
  private async storeNewest(engine: SyncEngine, rid: string, messages: Doc[], older: string | null): Promise<void> {
    const held = await this.newestHeld(engine, rid);
    const floor = reach(messages);
    const gap = held !== null && floor !== null && floor > held && messages.length >= TEAMS_HISTORY_PAGE
      && (await this.fresh(engine, rid, messages)).length === messages.length;
    if (gap) await engine.syncStore.clearRoomMessages(rid);
    await this.ingest(engine, rid, messages);
    if (gap || held === null || !this.older.has(rid)) this.older.set(rid, older);
  }

  /** A page of the whole history for the chat export, newest first; `next` null at the conversation's first message. */
  async exportPage(rid: string, cursor: string | null): Promise<{ messages: Doc[]; next: string | null }> {
    const url = cursor !== null ? await this.client.trusted(cursor) : await this.client.conversation(rid, ['messages'], `${VIEW}&pageSize=${EXPORT_PAGE}`);
    if (!url) throw new TeamsError('history_link_refused');
    let { messages, older } = await this.page(url, rid);
    for (let n = 0; n < EMPTY_PAGES && messages.length === 0 && older !== null; n++) {
      const link: string | null = await this.client.trusted(older);
      if (link === null) break;
      const before: string = older;
      ({ messages, older } = await this.page(link, rid));
      if (older === before) older = null;
    }
    await this.learnCalls(rid, messages);
    await this.namePeople(messages);
    return { messages, next: older };
  }

  /** Teams pages backward only: a bounded window of the past is not offered. */
  async range(): Promise<Doc[]> {
    throw new TeamsError('history_range_not_supported');
  }

  /** What arrived since the room's newest stored message; a full page means more
   *  came, and the newest page then replaces the stored ones it does not reach. */
  async catchUpRoom(engine: SyncEngine, rid: string, isDiscarded: () => boolean): Promise<void> {
    const since = await this.newestHeld(engine, rid);
    if (since === null || isDiscarded()) return;
    const missed = await this.page(await this.client.conversation(rid, ['messages'], `${VIEW}&pageSize=${TEAMS_HISTORY_PAGE}&startTime=${since}`), rid);
    if (isDiscarded()) return;
    if (missed.messages.length < TEAMS_HISTORY_PAGE) return this.ingest(engine, rid, missed.messages);
    const newest = await this.page(await this.client.conversation(rid, ['messages'], `${VIEW}&pageSize=${TEAMS_HISTORY_PAGE}`), rid);
    if (!isDiscarded()) await this.storeNewest(engine, rid, newest.messages, newest.older);
  }

  /** A channel thread's root and replies, from the thread-scoped conversation. */
  async loadThread(engine: SyncEngine, threadId: string): Promise<void> {
    const target = splitId(threadId);
    if (!target) return;
    const root = await this.fetch(threadId);
    if (root) await engine.ingestMessages([root]);
    const scoped = `${target.rid};messageid=${target.server}`;
    let url: string | null = await this.client.conversation(scoped, ['messages'], `${VIEW}&pageSize=${TEAMS_HISTORY_PAGE}`);
    for (let n = 0; n < THREAD_PAGES && url !== null; n++) {
      const page: { messages: Doc[]; older: string | null } | null = await this.page(url, target.rid).catch((e) => {
        if (n === 0) throw e;
        return null;
      });
      if (page === null) return;
      const known: boolean = (await this.fresh(engine, target.rid, page.messages)).length === 0;
      await this.ingest(engine, target.rid, page.messages);
      const next: string | null = page.messages.length === 0 || (known && n > 0) ? null : await this.client.trusted(page.older);
      url = next === url ? null : next;
    }
  }

  /** A chat a live message names that no list holds yet, someone new writing
   *  first: read on its own and filed at once, kept until the lists catch up.
   *  `resource` stands in for its last message when it has none. */
  async adopt(rid: string, resource: Doc): Promise<void> {
    const doc = await this.client.roomDocument(rid).catch(() => null);
    if (!doc) return;
    if (str(resource, 'id') !== null && str(doc.lastMessage as Doc | undefined ?? {}, 'id') === null) doc.lastMessage = resource;
    const chat = listedChat(doc);
    if (!chat) return;
    if (nameless(chat)) {
      await this.readGroupPeople(rid);
      chat.members = this.groupPeople.get(rid) ?? [];
    }
    this.directory?.learn({ from: str(chat.lastMessage as Doc, 'from'), imdisplayname: str(chat.lastMessage as Doc, 'imDisplayName') });
    const unnamed = (chat.members as Doc[]).map((m) => str(m, 'mri')).filter((m): m is string => m !== null && m !== this.me && this.directory?.name(m) === null);
    for (const row of await this.client.profiles(unnamed).catch(() => [] as Doc[])) {
      const mri = str(row, 'mri'), name = str(row, 'displayName');
      if (mri && name) this.directory?.remember(mri, name);
    }
    this.rooms.open(chat);
  }

  /** The chat service's copy of a known room into its entry; answers its document. */
  async reread(rid: string): Promise<Doc | null> {
    const doc = await this.client.roomDocument(rid).catch(() => null);
    return doc && this.rooms.withState(rid, doc);
  }

  /** Reads what a room missed before a pushed message is stored on top of it:
   *  with that message held, the hole would no longer show. */
  async fillBefore(engine: SyncEngine, rid: string, id: number): Promise<void> {
    const stored = await this.newestHeld(engine, rid);
    if (stored === null) return;
    const listed = this.rooms.lastId(rid);
    if (listed !== null && listed > Math.max(stored, this.live.get(rid) ?? 0) && listed < id) {
      try { await this.catchUpRoom(engine, rid, () => false); } catch { return; }
    }
    this.live.set(rid, Math.max(id, this.live.get(rid) ?? 0));
  }

  /** The newest message the room itself shows, for its preview once the previewed one is deleted. */
  async newestShown(rid: string): Promise<Doc | null | undefined> {
    try {
      const { messages } = await this.page(await this.client.conversation(rid, ['messages'], `${VIEW}&pageSize=${PREVIEW_LOOKBACK}`), rid);
      return messages.find((m) => {
        const id = str(m, 'id');
        return id !== null && !deleted(m) && PREVIEWED.has(str(m, 'messagetype') ?? '') && rootOf(m, id) === null;
      }) ?? null;
    } catch {
      return undefined;
    }
  }

  /** The service's copy of one message, tagged with its room, not stored. */
  async fetch(id: string): Promise<Doc | null> {
    const target = splitId(id);
    if (!target) return null;
    try {
      const body = (await this.client.chat('GET', await this.client.conversation(target.rid, ['messages', target.server], VIEW))).body;
      return { ...body, __rid: target.rid };
    } catch (e) {
      if (e instanceof TeamsError && e.status === 404) return null;
      throw e;
    }
  }
}
