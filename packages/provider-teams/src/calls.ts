/**
 * Teams calls in the app's call screen. The voice engine carries itself
 * (`calling.ts`) a call started in a chat, any call of a channel or a meeting
 * chat (`joinsInRoom`: the call running there is joined, else the meeting's,
 * and a channel with neither starts one), and a group chat's: the one running
 * there joined, else one placed ringing its people (a Join with none running
 * fails). What it cannot carry, the call screen says so with Teams in the
 * browser. A call card's id is its start message: Join opens a channel
 * call's own join page (`meetupLink`, the starter as organizer), a chat call's
 * conversation page. Starting one in a chat opens Teams' call link ringing its
 * people by their sign-in names. A channel's page needs its team's Graph group
 * id, from the aggregator entry when it carries it; a chat's only the tenant.
 * Mirrors `TeamsSync::call_url` and `join_url` in
 * `apps/desktop/crates/rv-core/src/teams/sync.rs`.
 */

import { CallRecord, outcome } from '@rocket-vibe/provider-api/callRecord';
import { leftHere, type ExternalCallEngine, type NativeCalls } from '@rocket-vibe/provider-api/calls';
import { meetingJoin, runningCall, type MeetingJoin, type TeamsAnswering } from './calling.ts';
import { answerExternalCall, CallRefused, joinThreadCall, placeExternalCall } from './running.ts';
import { guid, TeamsError } from './auth.ts';
import type { TeamsClient } from './client.ts';
import type { TeamsRooms } from './sync.ts';
import { callAllowed, callLink, callPeople, channelLink, chatLink, isGroupChat, meetupLink, mriOf, objectId, splitId, str } from './translate.ts';

const VIEW = 'view=msnp24Equivalent%7CsupportsMessageProperties';

export function meetingLink(link: string): { thread: string; invitation: MeetingJoin | null } | null {
  try {
    const url = new URL(link.trim());
    if (url.origin !== 'https://teams.microsoft.com') return null;
    const match = /^\/l\/meetup-join\/([^/]+)\/(\d+)$/.exec(url.pathname);
    if (!match) return null;
    const thread = decodeURIComponent(match[1]);
    if (!/^19:meeting_[a-z0-9_=-]+@thread\.v2$/i.test(thread)) return null;
    const context = JSON.parse(url.searchParams.get('context') ?? '{}');
    const invitation = guid(context?.Oid) && guid(context?.Tid)
      ? { thread, message: match[2], organizer: context.Oid, tenant: context.Tid } : null;
    return { thread, invitation };
  } catch { return null; }
}

export async function meetingRoster(client: TeamsClient, room: string, invited: boolean) {
  try { return await client.roster(room); }
  catch (error) {
    if (invited && error instanceof TeamsError && [403, 404].includes(error.status)) return {};
    throw error;
  }
}

/** What a phone number's MRI starts with. */
const PHONE = '4:';
const ROUTE_WAIT_MS = 20_000;

export async function routeOf(socket: Pick<CallSocket, 'route'>, waitMs = ROUTE_WAIT_MS): Promise<string | null> {
  const deadline = Date.now() + waitMs;
  for (;;) {
    const route = socket.route();
    if (route !== null || Date.now() >= deadline) return route;
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
}

/** What a call carried by the voice engine needs of the account's socket. */
export type CallSocket = {
  /** The registration's route, which a call's callbacks live under; null until registered. */
  route: () => string | null;
  pushes: (listener: (envelope: Record<string, unknown>) => void) => () => void;
  /** Tells each conversation Teams says is over, by its controller. */
  over?: (listener: (conversation: string) => void) => () => void;
  /** Tells each loss and return of the socket. */
  up?: (listener: (up: boolean) => void) => () => void;
  /** Has the sockets prove they still work. */
  prove?: () => void;
  /** The record of the call ringing in this room, handed over to its answer. */
  answering?: (room: string) => CallRecord | null;
  id: () => string;
  name: string;
  /** The ringing calls that can be answered here, by room. */
  invitations?: Map<string, MeetingJoin>;
  answerable?: Map<string, TeamsAnswering>;
};

export const TEAMS_RING_PREFIX = 'teams-ring:';

export function teamsCalls(client: TeamsClient, rooms: TeamsRooms, tenant: string, me: string, socket?: CallSocket): NativeCalls {
  const url = async (rid: string): Promise<string> => {
    const known = rooms.entries.get(rid);
    if (!known?.team) return chatLink(rid, tenant);
    const group = str(known.entry, 'groupId') ?? await client.parentTeam(rid);
    return channelLink(rid, str(known.entry, 'displayName') ?? rid, group, tenant);
  };
  const join = async (id: string): Promise<string> => {
    if (id.startsWith(TEAMS_RING_PREFIX)) throw new Error('call_not_answerable');
    if (id.startsWith('https://')) {
      if (!callAllowed(id)) throw new Error('call_url_invalid');
      return id;
    }
    const call = splitId(id);
    if (!call) return url(id);
    if (!rooms.entries.get(call.rid)?.team) return url(call.rid);
    const start = (await client.chat('GET', await client.conversation(call.rid, ['messages', call.server], VIEW))).body;
    const organizer = objectId(mriOf(str(start, 'from') ?? ''));
    return organizer ? meetupLink(call.rid, call.server, tenant, organizer) : url(call.rid);
  };
  // A channel's or a meeting chat's call is the thread's own: joined, never rung.
  const threadCall = (rid: string): boolean => {
    const known = rooms.entries.get(rid);
    return known !== undefined && (Boolean(known.team) || str(known.entry, 'chatType') === 'meeting');
  };
  const ring = async (rid: string): Promise<string | null> => {
    const known = rooms.entries.get(rid);
    if (!known || threadCall(rid)) return null;
    const people = callPeople(me, known.entry);
    if (people.length === 0) return null;
    const rows = await client.profiles([...people, me]).catch(() => []);
    const upn = (mri: string) => {
      const row = rows.find((r) => str(r, 'mri')?.toLowerCase() === mri.toLowerCase());
      return row ? str(row, 'userPrincipalName') : null;
    };
    return callLink(people.map(upn).filter((u): u is string => u !== null), upn(me));
  };
  const targets = (rid: string): { people: string[]; thread: string | null } | null => {
    const known = rooms.entries.get(rid);
    if (!known || known.team) return null;
    const people = callPeople(me, known.entry);
    const thread = people.length > 1 || isGroupChat(known.entry) ? rid : null;
    if (people.length === 0 && thread === null) return null;
    return { people, thread };
  };
  const deps = (surl: string, s: CallSocket, record: CallRecord) => ({
    record,
    post: (url: string, chain: string, body: Record<string, unknown>, signal?: AbortSignal) => client.callingPost(url, chain, s.id(), body, signal),
    poll: (url: string, chain: string, signal?: AbortSignal) => client.callingPoll(url, chain, s.id(), signal),
    put: (url: string, chain: string, body: Record<string, unknown>, signal?: AbortSignal) => client.callingPut(url, chain, s.id(), body, signal),
    relays: (signal?: AbortSignal) => client.relayTokens(signal),
    pushes: s.pushes,
    over: s.over,
    id: s.id,
    me: { mri: me, name: s.name },
    surl,
    route: () => s.route(),
    up: s.up,
    prove: s.prove,
  });
  /** Carries a call with its record: what the socket and the media do until it ends, and why it was not placed. */
  const recorded = async (record: CallRecord, s: CallSocket, engine: ExternalCallEngine, carry: (surl: string) => Promise<void>, refusal: string) => {
    const media = engine.media?.((news) => record.media(news, engine.microphone?.() === false));
    const up = s.up?.((now) => record.step('socket', now ? 'back' : 'lost'));
    record.atEnd(() => { media?.(); up?.(); });
    try {
      const surl = await routeOf(s);
      if (surl === null) throw new Error(refusal);
      record.step('address', 'ready');
      await carry(surl);
    } catch (error) {
      if (leftHere(error)) record.end('by the user', 'left');
      else {
        record.step('not placed', outcome(error));
        record.end('by the app', 'connect_failed');
      }
      throw error;
    }
  };
  const external = socket === undefined ? {} : {
    placeable: (room: string) => threadCall(room) || targets(room) !== null,
    joinsInRoom: threadCall,
    placeExternal: async (room: string, engine: ExternalCallEngine, join = false) => {
      const record = new CallRecord('outgoing');
      await recorded(record, socket, engine, async (surl) => {
        if (threadCall(room)) {
          const invitation = socket.invitations?.get(room);
          const join = meetingJoin(await meetingRoster(client, room, !!invitation), room, tenant) ?? invitation ?? null;
          if (join === null && !rooms.entries.get(room)?.team) throw new Error('call_not_placeable');
          await joinThreadCall(deps(surl, socket, record), engine, room, join);
          return;
        }
        const target = targets(room);
        if (target === null) throw new Error('call_not_placeable');
        if (target.thread !== null) {
          let doc: Record<string, unknown> | null;
          try { doc = await client.roster(room); }
          catch (error) {
            if (join) throw error;
            doc = null;
          }
          const running = doc === null ? null : runningCall(doc, room, tenant);
          if (running === null && join) throw new Error('call_not_running');
          await joinThreadCall(deps(surl, socket, record), engine, room, running ?? { ring: target.people });
          return;
        }
        record.step('rings', target.people.length > 1 ? 'group' : target.people[0]!.startsWith(PHONE) ? 'phone' : '1:1');
        await placeExternalCall(deps(surl, socket, record), engine, target.people, target.thread);
      }, 'call_not_placeable');
    },
    answerable: (room: string) => socket.answerable?.has(room) === true,
    answerExternal: async (room: string, engine: ExternalCallEngine) => {
      const ring = socket.answerable?.get(room);
      const record = socket.answering?.(room) ?? new CallRecord('incoming');
      await recorded(record, socket, engine, async (surl) => {
        if (ring === undefined) throw new Error('call_not_answerable');
        socket.answerable?.delete(room);
        if (targets(room)?.thread != null) {
          const running = runningCall(await client.roster(room), room, tenant);
          if (running === null) throw new Error('call_not_running');
          await joinThreadCall(deps(surl, socket, record), engine, room, running);
          return;
        }
        try {
          await answerExternalCall(deps(surl, socket, record), engine, ring, targets(room)?.people[0] ?? null);
        } catch (error) {
          const over = error instanceof CallRefused && [404, 412, 487].includes(error.status);
          if (error instanceof CallRefused && error.step === 'attach' && !over && !socket.answerable?.has(room)) socket.answerable?.set(room, ring);
          if (over) record.end('by Teams', 'cancelled');
          throw over ? new Error('call_over') : error;
        }
      }, 'call_not_answerable');
    },
  };
  return {
    ...external,
    available: async () => true,
    memo: () => true,
    start: async (room) => (await ring(room)) ?? url(room),
    join: async (id) => join(id),
  };
}
