/**
 * Assembles a Teams `Provider` for a session. Rooms, read state and history
 * come from the aggregator and the chat service, live updates over Trouter.
 * Text goes out through the outbox; edit, delete, react, pin and mark read
 * through the actions; calls open the conversation in Teams itself. The
 * pinned/saved panel and saves are still to come, and the capabilities hide them.
 */

import type { DdpEvent } from '@rocket-vibe/provider-api/ddp';
import { CallRecord } from '@rocket-vibe/provider-api/callRecord';
import { SERVER_RING_MS, type CallSignal } from '@rocket-vibe/provider-api/calls';
import { setDownloadResolver } from '@rocket-vibe/provider-api/downloadResolver';
import { setMediaLease } from '@rocket-vibe/provider-api/mediaAuth';
import { STREAM_NOTIFY_ROOM_TYPING, TYPING_ACTIVITY } from '@rocket-vibe/provider-api/typing';
import { presenceRows, presenceEvents, readPresence, statusAvailability } from './presence.ts';
import type { Session, TokenRejection } from '@rocket-vibe/provider-api/session';
import type { LocalMessage } from '@rocket-vibe/provider-api/rows';
import type { SyncEngine } from '@rocket-vibe/provider-api/sync';
import { NOTES_CONFLICT, type Capabilities, type EditableSettings, type HistoryPage, type Listener, type MemberPage, type Provider, type ProviderError, type RoomInformation, type RoomNotes, type RoomSettingsChange } from '@rocket-vibe/provider-api/provider';
import { TeamsError, TeamsTokens } from './auth.ts';
import { TeamsClient } from './client.ts';
import { TeamsMessageActions, TeamsOutbox } from './outbox.ts';
import { TeamsMentionSearch } from './mentions.ts';
import { TeamsUploadQueue } from './uploads.ts';
import { TEAMS_RING_PREFIX, teamsCalls, meetingLink, meetingRoster } from './calls.ts';
import { NOTES_CREATED, NOTES_SAVE_CONFLICT, notesEdit, notesPage, notesSubmit, followNotes, readNotes, type NotesPage, type NotesText } from './notes.ts';
import { TEAMS_EVENTS, TEAMS_HISTORY_PAGE, THREAD_COUNTERS, TeamsRooms, TeamsSync, TeamsThreads, TeamsTranslator, historyMessages } from './sync.ts';
import { EVERYONE, SELF_CHAT, TeamsDirectory, channelRoom, chatRoom, conversationOf, conversationTopic, deleted, isChannel, isGraphShare, isGroupChat, mriOf, newOneOnOne, oneOnOneId, people, profileFields, rootOf, rosterPage, searchHits, str, toMessage } from './translate.ts';
import { CALL_AGENT_COLLECTION, CALL_COLLECTION, TeamsTrouter, endpointId, type CallPush } from './trouter.ts';
import type { MeetingJoin, TeamsAnswering } from './calling.ts';
import { teamsReadReceipts } from './receipts.ts';
import { TeamsThreadInbox, TeamsThreadMarks } from './threads.ts';

type Doc = Record<string, unknown>;

const PINNED_LOOKBACK = 200;
const TEAMS_THREAD_POLL_MS = 30_000;

/** A room's pinned messages among its newest `PINNED_LOOKBACK`, newest first:
 *  Teams has no list of them, its web app filters the messages it holds on
 *  `properties.pinned`. Mirrors `TeamsSync::pinned` in the desktop core. */
export async function teamsPinned(client: TeamsClient, directory: TeamsDirectory, rid: string): Promise<LocalMessage[]> {
  const url = await client.conversation(rid, ['messages'], `view=msnp24Equivalent%7CsupportsMessageProperties&pageSize=${PINNED_LOOKBACK}`);
  const body = (await client.chat('GET', url)).body;
  return (Array.isArray(body.messages) ? (body.messages as Doc[]) : [])
    .map((m) => toMessage(rid, m, directory))
    .filter((m): m is LocalMessage => m?.pinned === true)
    .sort((a, b) => b.ts - a.ts);
}

/** The chat's notes page, named by the newest `FileAdd` event among the chat's
 *  newest `PINNED_LOOKBACK` messages; `null` when the chat has none. */
async function notesPageOf(client: TeamsClient, directory: TeamsDirectory, rid: string): Promise<NotesPage | null> {
  const url = await client.conversation(rid, ['messages'], `view=msnp24Equivalent%7CsupportsMessageProperties&pageSize=${PINNED_LOOKBACK}`);
  const body = (await client.chat('GET', url)).body;
  const created = (Array.isArray(body.messages) ? (body.messages as Doc[]) : [])
    .map((m) => toMessage(rid, m, directory))
    .filter((m): m is LocalMessage => m?.systemType === NOTES_CREATED && typeof m.text === 'string')
    .sort((a, b) => b.ts - a.ts)[0];
  return created?.text ? notesPage(created.text) : null;
}

/** The page read whole: its latest snapshot, then the operations after it. */
async function notesRead(client: TeamsClient, page: NotesPage): Promise<NotesText> {
  const snapshot = await client.notesStream(page, '/snapshots/trees/latest?ump=1');
  const latest = typeof snapshot.latestSequenceNumber === 'number' ? snapshot.latestSequenceNumber : 0;
  // The service refuses an open range ("must specify 'AND' filter").
  const later = await client
    .notesStream(page, `?ump=1&filter=sequenceNumber%20ge%20${latest + 1}%20and%20sequenceNumber%20le%20${latest + 5000}`)
    .then((b) => (Array.isArray(b.value) ? b.value : []))
    .catch(() => []);
  const text = readNotes(snapshot, later);
  if (text === null) throw new TeamsError('notes_format');
  return text;
}

const asNotes = (text: NotesText): RoomNotes =>
  ({ markdown: text.markdown, revision: String(text.sequence), editable: true, updatedBy: text.updatedBy, updatedAt: text.updatedAt });

/** A chat's notes; a chat without a page reads as empty. Mirrors `TeamsSync::notes`. */
export async function teamsNotes(client: TeamsClient, directory: TeamsDirectory, rid: string): Promise<RoomNotes> {
  const page = await notesPageOf(client, directory, rid);
  if (page === null) return { markdown: '', revision: '0', editable: false, updatedBy: null, updatedAt: null };
  return asNotes(await notesRead(client, page));
}

/** Saves a chat's notes over `revision`, rewriting the paragraphs that changed
 *  through Fluid's delta stream; a page changed since fails with
 *  `NOTES_CONFLICT`. Mirrors `TeamsSync::save_notes`. */
export async function saveTeamsNotes(client: TeamsClient, directory: TeamsDirectory, me: string, rid: string, markdown: string, revision: string): Promise<RoomNotes> {
  const page = await notesPageOf(client, directory, rid);
  if (page === null) throw new TeamsError('notes_none');
  const current = await notesRead(client, page);
  if (String(current.sequence) !== revision) throw new TeamsError(NOTES_CONFLICT);
  const author = { id: me, name: directory.shown(me), timestamp: Date.now(), dataSource: 0 };
  let ops: ReturnType<typeof notesEdit>;
  try {
    ops = notesEdit(current, markdown, author);
  } catch (e) {
    throw new TeamsError(e instanceof Error ? e.message : 'notes_save');
  }
  if (ops.length === 0) return asNotes(current);
  const [session, push] = await Promise.all([client.notesJoin(page), client.notesPush()]);
  let sequenced: number;
  try {
    sequenced = await notesSubmit(session, push, current, ops);
  } catch (e) {
    throw new TeamsError(e instanceof Error && e.message === NOTES_SAVE_CONFLICT ? NOTES_CONFLICT : 'notes_save');
  }
  // The op stream serves a sequenced op a moment after the socket confirms it.
  for (let attempt = 0; attempt < 10; attempt++) {
    const text = await notesRead(client, page);
    if (text.sequence >= sequenced) return asNotes(text);
    await new Promise((r) => setTimeout(r, 700));
  }
  return asNotes(await notesRead(client, page));
}

export const TEAMS_CAPABILITIES: Capabilities = {
  editing: true,
  deletion: true,
  files: true,
  threads: true,
  threadsIn: isChannel,
  reactions: true,
  marks: true,
  stars: false,
  profile: true,
  roomInfo: true,
  roomSettings: true,
  roomRoleList: true,
  leaveRoom: false,
  roomFavorites: false,
  roomReads: false,
  quotes: true,
  alsoInRoom: false,
  voice: false,
  administration: false,
  reports: false,
  scheduledMessages: false,
  sending: true,
  directMessages: true,
  typing: true,
  presence: true,
  push: false,
  e2ee: false,
  customEmojis: true,
  videoCall: true,
  search: true,
  notes: true,
  threadTemplate: 'tmid',
};

export type TeamsProviderOptions = { fetch?: typeof fetch; listener?: Listener };

const refuse = (what: string) => () => Promise.reject(new TeamsError(`${what}_not_supported`));

const ringOwners = new WeakMap<DdpEvent, {
  origin: string;
  user: string;
  rid: string;
  release(): { record: CallRecord; until: number } | null;
}>();

export function createTeamsProvider(session: Session, rest: TokenRejection, generateId: () => string, options: TeamsProviderOptions = {}): Provider {
  const directory = new TeamsDirectory();
  directory.remember(session.userId, session.username);
  // Images on Teams' object store answer to the skype token in asyncgw's own
  // form; the lease follows every renewal of that token.
  const tokens = new TeamsTokens(session, {
    fetch: options.fetch,
    onSkype: (skype, routes) => {
      directory.ams = routes.ams ?? null;
      if (routes.ams) setMediaLease(routes.ams, session.authToken, session.userId, { Authorization: `skype_token ${skype}` });
    },
    onRefused: () => rest.onTokenRejected?.(session.authToken),
  });
  const client = new TeamsClient(tokens, {
    fetch: options.fetch,
    me: session.userId,
    isChat: (rid) => rooms.entries.has(rid) && !rooms.entries.get(rid)?.team,
  });
  // Teams file downloads resolve a SharePoint share to its pre-signed Graph
  // url just before the transfer; registered for the message row to reach.
  setDownloadResolver(session.baseUrl.replace(/\/+$/, ''), (url) => (isGraphShare(url) ? client.downloadUrl(url).catch(() => url) : Promise.resolve(url)));
  const rooms = new TeamsRooms();
  const threads = new TeamsThreads();
  const sync = new TeamsSync(client, rooms, threads, directory, session.userId);
  const mentionSearch = new TeamsMentionSearch(client, directory, session.userId);
  const groupChat = (rid: string) => {
    const known = rooms.entries.get(rid);
    return known !== undefined && !known.team && isGroupChat(known.entry);
  };
  const translator = new TeamsTranslator(directory, session.userId, threads);
  const newest = new Map<string, string>();
  const typed = new Map<string, number>();
  const online = () => listener.state === 'authenticated';
  let engine: SyncEngine | null = null;
  const inbox = new TeamsThreadInbox({
    source: { feed: () => client.activityFeed(), fetch: (id) => sync.fetch(id) },
    rooms, threads, directory, me: session.userId,
    marks: new TeamsThreadMarks(() => engine?.syncStore ?? null),
  });
  const ingestOne = async (raw: Doc) => {
    const rid = str(raw, '__rid') ?? conversationOf(raw);
    const id = str(raw, 'id');
    if (rid && id && /^\d+$/.test(id) && Number(id) > Number(newest.get(rid)?.split('/').pop() ?? 0)) newest.set(rid, `${rid}/${id}`);
  };
  const expand = async (name: string, resource: Doc): Promise<DdpEvent[]> => {
    const rid = conversationOf(resource);
    if (!rid) return [];
    // A typing control message is not a message: it feeds the typing indicator.
    const control = str(resource, 'messagetype') ?? '';
    if (control === 'Control/Typing' || control === 'Control/ClearTyping') {
      if (mriOf(str(resource, 'from') ?? '') === session.userId) return [];
      const who = str(resource, 'imdisplayname') ?? directory.shown(mriOf(str(resource, 'from') ?? ''));
      const active = control === 'Control/Typing';
      return who ? [{ collection: STREAM_NOTIFY_ROOM_TYPING, eventKey: `${rid}/user-activity`, args: [who, active ? [TYPING_ACTIVITY] : []] }] : [];
    }
    const listed = (entry: Doc | null): DdpEvent[] => (entry === null ? [] : [
      { collection: TEAMS_EVENTS, eventKey: 'room', args: [entry] },
      { collection: TEAMS_EVENTS, eventKey: 'subscription', args: [entry] },
    ]);
    if (name === 'ConversationUpdate' || name === 'ThreadUpdate') {
      if (rooms.entries.has(rid)) return listed(name === 'ThreadUpdate' ? await sync.reread(rid) : rooms.withState(rid, resource));
      if (isChannel(rid) || !(rid.startsWith('19:') || rid === SELF_CHAT)) return [];
      await sync.adopt(rid, {});
      return listed(rooms.withState(rid, {}));
    }
    await sync.learnCalls(rid, [resource], engine?.syncStore);
    const events: DdpEvent[] = [{ collection: TEAMS_EVENTS, eventKey: name, args: [{ ...resource, __rid: rid }] }];
    const id = str(resource, 'id');
    const post = id === null ? null : rootOf(resource, id);
    if (post !== null) {
      events.push({ collection: TEAMS_EVENTS, eventKey: THREAD_COUNTERS, args: [{ id: `${rid}/${post}` }] });
      inbox.changed();
    }
    if (name === 'NewMessage' && !rooms.isPreview(rid, resource)) {
      await ingestOne({ ...resource, __rid: rid });
      if (!rooms.entries.has(rid)) await sync.adopt(rid, resource);
      else if (str(resource, 'messagetype') === 'ThreadActivity/TopicUpdate') events.push(...listed(await sync.reread(rid)));
      const mine = mriOf(str(resource, 'from') ?? '') === session.userId;
      const shown = toMessage(rid, resource, directory) !== null;
      if (shown && engine) await sync.fillBefore(engine, rid, Number(id));
      if (shown && id !== null && rootOf(resource, id) === null) events.push(...listed(rooms.withLast(rid, resource, mine)));
    } else if (rooms.isPreview(rid, resource)) {
      const next = deleted(resource) ? await sync.newestShown(rid) : resource;
      const entry = next === undefined ? null : rooms.withPreview(rid, next);
      if (entry) events.push({ collection: TEAMS_EVENTS, eventKey: 'room', args: [entry] });
    }
    return events;
  };
  // Read and watched: Teams pushes the changes of the people subscribed only.
  const loadPresence = async () => {
    const mris = [...new Set([session.userId, ...directory.displayNames().keys()])];
    const route = listener instanceof TeamsTrouter ? listener.presenceRoute() : null;
    if (route) await client.subscribePresence(route.uri, route.registration, mris).catch(() => {});
    const rows = [];
    for (let i = 0; i < mris.length; i += 100) rows.push(...await readPresence(client, mris.slice(i, i + 100)));
    return rows;
  };
  const listener = options.listener ?? new TeamsTrouter(tokens, expand, {
    fetch: options.fetch,
    refreshPresence: async () => presenceEvents(await loadPresence()),
    announce: (registration, online) => client.announceEndpoint(registration, online),
  });
  let keptOnline = true;
  let messageActions: TeamsMessageActions | null = null;
  const actionsFor = (ingest: (raw: Doc) => Promise<void>) => (messageActions ??= new TeamsMessageActions(client, ingest, directory, groupChat,
    async (id) => (await engine?.syncStore.copies?.(id)) ?? [id]));
  let ingestLive: (raw: Doc) => Promise<void> = async () => {};
  // Pins are channel-scoped under the parent team; a chat (group or 1:1) has no
  // team here and cannot be pinned through this surface.
  const pinAction = (rid: string, mid: string, on: boolean): Promise<void> => {
    const team = rooms.entries.get(rid)?.team?.id;
    if (!team) return Promise.reject(new TeamsError('pin_requires_channel'));
    return actionsFor(ingestLive).setPinned(team, rid, mid, on);
  };

  /** The ringing calls that can be answered natively, by room. */
  const invitations = new Map<string, MeetingJoin>();
  const meetings = new Map<string, string>();
  const answerable = new Map<string, TeamsAnswering>();
  const rings = new Map<string, { rid: string; call: string; message: string; record: CallRecord | null }>();
  const calls = teamsCalls(client, rooms, session.teamsTenantId ?? '', session.userId, listener instanceof TeamsTrouter ? {
    answerable, invitations,
    up: (handle) => listener.onUp(handle),
    prove: () => void listener.checkAlive(),
    answering: (room) => {
      const ringing = rings.get(room);
      if (!ringing) return null;
      const { record } = ringing;
      ringing.record = null;
      return record;
    },
    route: () => listener.presenceRoute()?.uri.replace(/unifiedPresenceService$/, '') ?? null,
    pushes: (handle) => listener.onEvent((event) => {
      if (event.collection === CALL_AGENT_COLLECTION) handle(event.args[0] as Record<string, unknown>);
    }),
    over: (handle) => listener.onEvent((event) => {
      const push = event.collection === CALL_COLLECTION ? (event.args[0] as CallPush) : null;
      if (push?.kind === 'moved' && push.conversation !== null) handle(push.conversation);
    }),
    id: () => endpointId(),
    name: session.username,
  } : undefined);
  /** The `reject` link of each ringing call, by the call id the prompt declines. */
  const declines = new Map<string, string>();
  const ended = new Set<string>();

  return {
    identity: { kind: 'teams', origin: session.baseUrl, accountId: session.userId, instanceId: null, generation: null },
    describeError: describeTeamsError,
    capabilities: TEAMS_CAPABILITIES,
    listCustomEmojis: () => client.customEmojis(),
    calls: { ...calls, decline: async (id: string) => {
      const ringing = rings.get(id);
      if (ringing) {
        ringing.record?.end('by the user', 'declined');
        answerable.delete(ringing.rid);
        rings.delete(id);
      }
      const link = declines.get(id); declines.delete(id); if (link) await client.declineCall(link);
    } },
    ...(listener instanceof TeamsTrouter ? { callsLost: {
      read: () => listener.callsLost() && listener.state === 'authenticated',
      subscribe: (told: () => void) => {
        const stop = [listener.onCallsLost(told), listener.onUp(told)];
        return () => { for (const end of stop) end(); };
      },
    } } : {}),
    callSignal: (event: DdpEvent, occupiedRooms?: ReadonlySet<string>) => {
      if (event.collection !== CALL_COLLECTION) return null;
      const signal = callSignal(event.args[0] as CallPush, session.userId);
      if (signal?.kind === 'rung-over' && signal.messageId) {
        ended.add(signal.messageId);
        if (ended.size > 200) ended.delete(ended.values().next().value!);
      }
      if (signal?.kind === 'ring') {
        if (ended.has(signal.messageId)) return null;
        const push = event.args[0] as Extract<CallPush, { kind: 'ring' }>;
        const owner = ringOwners.get(event);
        const sameAccount = owner?.origin === session.baseUrl && owner.user === session.userId;
        const priorRoom = sameAccount ? owner.rid : signal.rid;
        const other = rings.get(priorRoom);
        const occupied = occupiedRooms?.has(priorRoom) || (other && other.message !== signal.messageId);
        const rid = occupied ? TEAMS_RING_PREFIX + signal.messageId : priorRoom;
        signal.callId = signal.rid = rid;
        if (push.reject) declines.set(signal.callId, push.reject);
        if (push.answer !== null) answerable.set(signal.rid, push.answer);
        if (rings.get(rid)?.message !== signal.messageId) {
          const prior = sameAccount ? owner.release() : null;
          const until = prior?.until ?? Date.now() + SERVER_RING_MS;
          const record = prior?.record ?? new CallRecord('incoming');
          if (!prior) record.step('rings', push.multiParty || push.thread !== null ? 'group' : '1:1', push.answer !== null ? 'can be answered here' : 'cannot be answered here');
          const rung = { rid: signal.rid, call: signal.callId, message: signal.messageId, record };
          rings.set(rid, rung);
          const release = () => {
            if (rings.get(rid) !== rung) return null;
            const pending = rung.record;
            rings.delete(rid);
            answerable.delete(rung.rid);
            declines.delete(rung.call);
            ringOwners.delete(event);
            return pending ? { record: pending, until } : null;
          };
          ringOwners.set(event, { origin: session.baseUrl, user: session.userId, rid, release });
          const unanswered = setTimeout(() => release()?.record.end('by the app', 'no_answer'), until - Date.now());
          (unanswered as { unref?: () => void }).unref?.();
        }
      } else if (signal?.kind === 'rung-over') {
        for (const ringing of rings.values()) {
          if (signal.messageId && signal.messageId !== ringing.message) continue;
          ringing.record?.end('by Teams', 'stopped ringing');
          declines.delete(ringing.call);
          answerable.delete(ringing.rid);
          rings.delete(ringing.rid);
          break;
        }
      }
      return signal;
    },
    listener,
    setTyping: (rid, active) => { if (typingDue(typed, rid, active)) void typingAction(client, directory, session, rid, active); },
    translator,
    actions: {
      async historyBefore(rid: string, _type: string, cursor: string | null): Promise<HistoryPage> {
        const { messages, next } = await sync.exportPage(rid, cursor);
        return { messages: historyMessages(translator, messages), next };
      },
      async roomInfo(rid: string): Promise<RoomInformation> {
        const cached = rooms.entries.get(rid);
        const room = cached
          ? cached.team
            ? channelRoom(cached.entry, null, directory)
            : chatRoom(session.userId, cached.entry, directory)
          : null;
        const doc = await client.roomDocument(rid).catch(() => ({}) as Doc);
        const roster = await client.roster(rid).catch(() => null);
        return {
          id: rid,
          name: room?.displayName ?? room?.name ?? '',
          type: room?.type ?? 'c',
          description: null,
          topic: conversationTopic(doc),
          announcement: null,
          members: roster ? rosterPage(roster, directory, '').total : null,
          readOnly: false,
        };
      },
      editableSettings: async (rid: string): Promise<EditableSettings | null> => {
        const known = rooms.entries.get(rid);
        const channel = known?.team && str(known.entry, 'groupId') && str(known.entry, 'substrateGroupId');
        return channel || (known && !known.team && isGroupChat(known.entry)) ? { name: true, texts: false, readOnly: false } : null;
      },
      saveRoomSettings: async (rid: string, fields: RoomSettingsChange): Promise<void> => {
        const known = rooms.entries.get(rid);
        if (fields.name === undefined) return;
        if (known && !known.team && isGroupChat(known.entry)) {
          await client.setTopic(rid, fields.name);
          known.entry.title = fields.name;
          if (engine) await engine.ingestSubscriptions([{ ...known.entry, __team: null }]);
          return;
        }
        const group = known?.team ? str(known.entry, 'groupId') : null;
        const oid = known?.team ? str(known.entry, 'substrateGroupId') : null;
        if (!known || !group || !oid) throw new TeamsError('team_not_found');
        await client.rename(group, oid, session.teamsTenantId ?? '', fields.name);
        known.entry.displayName = fields.name;
      },
      listMembers: async (rid: string, filter: string): Promise<MemberPage> =>
        rosterPage(await client.roster(rid).catch(() => ({}) as Doc), directory, filter),
      react: (rid, mid, emoji, put) => actionsFor(ingestLive).react(rid, mid, emoji, put),
      edit: (rid, mid, text) => actionsFor(ingestLive).edit(rid, mid, text),
      delete: (rid, mid) => actionsFor(ingestLive).delete(rid, mid),
      pin: (rid, mid) => pinAction(rid, mid, true),
      unpin: (rid, mid) => pinAction(rid, mid, false),
      star: refuse('star'),
      listPinned: (rid) => teamsPinned(client, directory, rid),
      liveNotes: (rid, changed, positions) => followNotes(async () => {
        const page = await notesPageOf(client, directory, rid);
        if (!page) return null;
        return Promise.all([client.notesJoin(page), client.notesPush()]);
      }, directory.name(session.userId) ?? session.username, changed, positions),
      roomNotes: (rid) => teamsNotes(client, directory, rid),
      saveRoomNotes: (rid, markdown, revision) => saveTeamsNotes(client, directory, session.userId, rid, markdown, revision),
      listStarred: async (): Promise<LocalMessage[]> => [],
      activity: () => inbox.activity(),
      threadInbox: (filter, cursor) => inbox.page(filter, cursor),
      threadTotals: () => inbox.totals(),
      markThreadRead: (rid, root, lastReply) => inbox.markRead(rid, root, lastReply),
      markAllThreadsRead: () => inbox.markAllRead(),
      onThreadsChanged: (listener) => inbox.onChanged(listener),
      threadPollMs: TEAMS_THREAD_POLL_MS,
      markRead: async (rid) => {
        const marked = await actionsFor(ingestLive).markRead(rid, newest.get(rid) ?? null, rooms.lastId(rid), rooms.entries.get(rid)?.entry);
        const entry = marked === null ? null : rooms.readUpTo(rid, marked);
        if (entry && engine) await engine.ingestSubscriptions([entry]);
      },
      openOrCreateGroupDm: async (people) => {
        const others = people.map((p) => p.uid ?? '');
        const { rid, chat } = await rooms.openGroup(client, session.userId, others);
        const raw = { ...chat, __team: null };
        if (engine) await engine.ingestSubscriptions([raw]);
        return { rid, rawRoom: raw };
      },
      openOrCreateDm: async (_name: string, uid?: string) => {
        const mri = uid ?? '';
        const chat = newOneOnOne(session.userId, mri, Date.now());
        const rid = chat ? str(chat, 'id') : null;
        if (!chat || !rid) throw new TeamsError('direct_message_unknown_person');
        const known = rooms.reveal(rid);
        if (known) {
          const raw = { ...known.entry, __team: known.team };
          if (engine) await engine.ingestSubscriptions([raw]);
          return { rid, rawRoom: raw };
        }
        rooms.open(chat);
        const raw = { ...chat, __team: null };
        if (engine) await engine.ingestSubscriptions([raw]);
        return { rid, rawRoom: raw };
      },
    },
    readReceipts: teamsReadReceipts(client, directory),
    keepOnline: {
      get: () => keptOnline,
      set: (on: boolean) => {
        keptOnline = on;
        (listener as Partial<TeamsTrouter>).setKeepOnline?.(on);
      },
    },
    meeting: async (link) => {
      const match = meetingLink(link);
      if (!match) return null;
      const { thread: id, invitation } = match;
      const roster: Doc = await meetingRoster(client, id, !!invitation);
      const name = str(roster.properties ?? roster.threadProperties, 'topic') ?? str(rooms.entries.get(id)?.entry, 'title') ?? id;
      if (invitation) invitations.set(id, invitation);
      meetings.set(id, name);
      return { id, name };
    },
    openMeeting: async (id) => {
      const title = meetings.get(id);
      if (!title) throw new TeamsError('meeting_unknown');
      const chat = rooms.reveal(id)?.entry ?? { id, title, chatType: 'meeting', members: [], isOneOnOne: false };
      rooms.open(chat);
      if (engine) await engine.ingestSubscriptions([{ ...chat, __team: null }]);
    },
    searchMentions: (rid, query) => mentionSearch.search(rid, query),
    mentionSpecials: (rid) => (groupChat(rid) ? [EVERYONE] : []),
    mentionSpecialsFirst: true,
    searchPeople: async (query) => {
      const results = await client.searchPeople(query);
      rooms.rememberGroups(results, session.userId);
      return people(results, session.userId).map((p) => {
        directory.remember(p.mri, p.name);
        return { id: p.mri, name: p.name, detail: p.upn ?? p.name };
      });
    },
    displayNames: {
      names: () => directory.displayNames(),
      statuses: () => new Map(),
      mentions: () => directory.mentionNames(),
      subscribe: (fn) => directory.onChange(fn),
    },
    loadPresence,
    ownActivity: {
      read: async () => {
        const [me] = presenceRows(await client.getPresence([session.userId]));
        if (!me) throw new TeamsError('presence_unknown');
        return me.status;
      },
      set: async (status) => { await client.setPresence(statusAvailability(status)); return status; },
    },
    profilePhoto: (id) => client.profilePhoto(id),
    async readProfile(target) {
      const mri = target.uid ?? (target.username !== undefined ? directory.mriOfToken(target.username) : null) ?? '';
      if (!mri) return undefined;
      const rows = await client.profiles([mri]).catch(() => [] as Doc[]);
      const row = rows.find((r) => (str(r, 'mri') ?? '').toLowerCase() === mri.toLowerCase()) ?? rows[0];
      return profileFields(mri, row, directory);
    },
    searchMessages: async (rid: string, text: string): Promise<LocalMessage[]> => {
      const body = await client.search(text).catch(() => ({}) as Doc);
      return searchHits(body, rid, directory);
    },
    initialSubscriptions: () => [],
    roomSubscriptions: () => [],
    privateNote: () => null,
    loadHistory: async (engine, rid, _type, latest) => {
      const page = await sync.loadHistory(engine, rid, latest);
      return page;
    },
    historyRange: () => sync.range(),
    fetchMessage: (id) => sync.fetch(id),
    historyPage: TEAMS_HISTORY_PAGE,
    loadThread: async (engine, threadId, isDiscarded) => { if (!isDiscarded()) await sync.loadThread(engine, threadId); },
    createOutbox: (store, ingest) => {
      ingestLive = async (raw) => { await ingestOne(raw); await ingest(raw); };
      return new TeamsOutbox({ store, client, directory, me: { id: session.userId, username: session.username }, generateId, ingest: ingestLive, groupChat, online });
    },
    createUploadQueue: (store, transport, ingest, hooks) =>
      new TeamsUploadQueue({ store, client, transport, directory, me: session.userId, generateId, ingest, deleteLocalFile: hooks?.deleteLocalFile, fileSize: hooks?.fileSize, groupChat, online }),
    catchUpGlobal: (current, isDiscarded) => { engine = current; return sync.catchUpGlobal(current, isDiscarded); },
    catchUpRoom: (engine, rid, isDiscarded) => sync.catchUpRoom(engine, rid, isDiscarded),
    reconcile: (engine, isDiscarded) => sync.reconcile(engine, isDiscarded),
  };
}

const TYPING_EVERY_MS = 20_000;

/** Teams' own pace: one typing message each 20 seconds and room, none in a
 *  channel. They share the quota of the messages themselves. */
export function typingDue(typed: Map<string, number>, rid: string, active: boolean, now = Date.now()): boolean {
  if (isChannel(rid)) return false;
  if (!active) return typed.delete(rid);
  if (now - (typed.get(rid) ?? -Infinity) < TYPING_EVERY_MS) return false;
  typed.set(rid, now);
  return true;
}

/** Tells the conversation I am typing, or stopped; a lost signal is harmless. */
export async function typingAction(client: TeamsClient, directory: TeamsDirectory, session: Session, rid: string, active: boolean): Promise<void> {
  try {
    const url = await client.conversation(rid, ['messages']);
    await client.chat('POST', url, {
      content: '', messagetype: active ? 'Control/Typing' : 'Control/ClearTyping',
      contenttype: 'Application/Message', imdisplayname: directory.shown(session.userId),
    });
  } catch {
    /* typing is best-effort */
  }
}

export function describeTeamsError(error: unknown, authenticated: boolean): ProviderError {
  if (error instanceof TeamsError) {
    return { code: error.code, status: error.status, requestId: null, retryAfter: error.retryAfter, rejectsSession: authenticated && error.rejectsSession, twoFactorChallenge: false };
  }
  return { code: 'connection_failed', status: 0, requestId: null, retryAfter: null, rejectsSession: false, twoFactorChallenge: false };
}

/** A call Teams pushed as the ring signal the app's ringer reads: a ring on
 *  the conversation it comes from (a 1:1 by both ids, a group by the thread
 *  the push names), whose call id opens that conversation in the call screen,
 *  where Teams' own client answers it. Mirrors `Session::teams_call`. */
export function callSignal(push: CallPush, me: string): CallSignal | null {
  if (push.kind === 'moved') return push.callId === null ? { kind: 'rung-over' } : { kind: 'rung-over', messageId: push.callId };
  if (push.callerMri === me) return null;
  const rid = push.thread ?? (push.multiParty ? null : oneOnOneId(me, push.callerMri)) ?? TEAMS_RING_PREFIX + push.callId;
  const number = push.callerMri.startsWith('4:') ? push.callerMri.slice(2) : '';
  const name = push.callerName?.trim() || null;
  const callerName = number && !name?.includes(number) ? (name ? name + ' (' + number + ')' : number) : name;
  return {
    kind: 'ring', rid, messageId: push.callId, callId: rid, callerId: push.callerMri, callerName,
    group: push.multiParty || push.thread !== null, declineOnly: push.answer === null,
  };
}
