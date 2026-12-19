/**
 * kChat's calls: kMeet meetings the kChat server opens, as Infomaniak's own
 * app does. `POST /conferences {channel_id}` starts one in a room (and posts
 * its `custom_call`), `POST /conferences/<id>/answer` joins one; both answer
 * the meeting's `url` and a `jwt` for it. The call view opens `url?jwt=`, on
 * kMeet's origin only. `POST /conferences/<id>/decline` declines a ringing one.
 */

import type { CallSignal } from '@rocket-vibe/provider-api/calls';
import type { NativeCalls } from '../../lib/call.ts';
import type { MmClient } from './client.ts';
import { isKmeetUrl } from './translator.ts';

type Conference = { channel_id?: unknown; id?: unknown; url?: unknown; jwt?: unknown };

type Doc = Record<string, unknown>;
type Meeting = { id: string; url: string; owner: boolean; joined: boolean; room: string };
const key = (id: string) => 'kmeet:' + id;
const valid = (id: unknown): id is string => typeof id === 'string' && /^[a-z0-9_-]+$/i.test(id);

export class Meetings {
  readonly rooms = new Map<string,Meeting>();
  private readonly posts = new Map<string,string>();

  event(name: string, data: Doc, me: string, type: unknown, busy: boolean): CallSignal | null {
    const room = data.channel_id, user = data.user_id;
    if (typeof room !== 'string') return null;
    const existing = this.rooms.get(room);
    if (name === 'conference_added') {
      const {id, url, create_at: ts} = data;
      if (!valid(id) || typeof url !== 'string' || !isKmeetUrl(url) || typeof user !== 'string' ||
          typeof ts !== 'number' || Math.abs(Date.now() - ts) > 40000) return null;
      if (existing?.id !== id) this.rooms.set(room, { id, url, room, owner: user === me, joined: false });
      if (user === me || busy || (type !== 'D' && type !== 'G')) return null;
      if (type === 'G') return {kind:'ring',rid:room,messageId:key(id),callId:id,callerId:user,callerName:null};
      return {kind:'call',rid:room,messageId:key(id),callId:id,authorId:user,ts};
    }
    if (!existing || (data.url && data.url !== existing.url) || (data.conference_id && data.conference_id !== existing.id)) return null;
    if (name === 'conference_deleted' || (user === me && ['conference_user_disconnected','conference_user_denied'].includes(name))) {
      this.rooms.delete(room);
    } else if (name === 'conference_user_connected' && user === me) existing.joined = true;
    else return null;
    return {kind:'over',messageId:key(existing.id)};
  }

  post(signal: CallSignal | null, busy: boolean): CallSignal | null {
    if (signal?.kind === 'over') {
      const id = this.posts.get(signal.messageId);
      this.posts.delete(signal.messageId);
      if (id) return {kind:'over',messageId:key(id)};
    }
    if (signal?.kind !== 'call') return signal;
    if (this.posts.size >= 200) this.posts.delete(this.posts.keys().next().value!);
    this.posts.set(signal.messageId,signal.callId);
    if (busy) return null;
    return {...signal, messageId: key(signal.callId)};
  }
}

export function kmeetCalls(client: MmClient, meetings = new Meetings()): NativeCalls {
  const meeting = (c: Conference): string => {
    if (typeof c.url !== 'string' || !isKmeetUrl(c.url)) throw new Error('call_url_invalid');
    return typeof c.jwt === 'string' && c.jwt !== '' ? `${c.url}?jwt=${encodeURIComponent(c.jwt)}` : c.url;
  };
  return {
    available: async () => true,
    memo: () => true,
    start: async (room, _membership, alive) => {
      const c = await client.post<Conference>('/conferences', { body: { channel_id: room } });
      if (!valid(c.id)) throw new Error('call_id_missing');
      if (!alive()) {
        await client.post('/conferences/' + c.id + '/cancel');
        throw new Error('cancelled');
      }
      const prior = meetings.rooms.get(room);
      meetings.rooms.set(room,{room,id:c.id,url:typeof c.url === 'string' ? c.url : '',owner:true,joined:prior?.id === c.id && prior.joined});
      return c.id;
    },
    join: async (id, scope, alive) => {
      if (!valid(id)) throw new Error('call_id_missing');
      const c = await client.post<Conference>(`/conferences/${encodeURIComponent(id)}/answer`);
      const url = meeting(c);
      const item = [...meetings.rooms.values()].find(m => m.id === id);
      const room = scope.room ?? (typeof c.channel_id === 'string' ? c.channel_id : undefined);
      if (item) item.url = String(c.url);
      else if (room && alive()) meetings.rooms.set(room,{room,id,url:String(c.url),owner:false,joined:false});
      if (!alive()) throw new Error('cancelled');
      return url;
    },
    finish: async (id, connected) => {
      const item = [...meetings.rooms.values()].find(m => m.id === id);
      if (!item) return;
      meetings.rooms.delete(item.room);
      const action = item.joined || connected ? 'leave' : item.owner ? 'cancel' : 'decline';
      await client.post(`/conferences/${encodeURIComponent(id)}/${action}`);
    },
    decline: async (id) => { if (!valid(id)) throw new Error('call_id_missing'); await client.post(`/conferences/${encodeURIComponent(id)}/decline`); },
  };
}
