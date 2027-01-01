/**
 * Video calls in the existing screens, with the session's provider.
 * Vibez uses the native binding below; Rocket.Chat keeps its REST
 * video-conference endpoints.
 *
 * The engine is the provider configured SERVER-SIDE (Jitsi on the target
 * `chat.barrut.me`). As everywhere, we ACT over REST, never a DDP method,
 * deprecated since 8.0:
 *
 *   - `video-conference.start`  creates the conference AND posts the call message
 *     in the room; returns a `callId`.
 *   - `video-conference.join`   returns the provider URL (JWT included) to open
 *     to enter the call.
 *   - `video-conference.capabilities` is the availability PROBE: the server
 *     answers 400 `no-videoconf-provider-app` when no provider is plugged in
 *     (the local Docker case), so we hide the call button.
 *
 * The call is RENDERED in a WebView (`app/call/[callId].tsx`): Jitsi is a web
 * app, so loading it in a WebView is the only reasonable IN-APP path. The native
 * Jitsi SDK targets `react-native ~0.79` (we are on 0.86) and ships
 * react-native-webrtc, too risky under the New Architecture for the gain.
 *
 * Module without `react-native`: it depends only on the REST client, like `rest.ts`.
 */

import type { CallCheck } from './callRing.ts';
import { RestError, isTokenRejected } from './rest.ts';
import type { RestClient } from './rest.ts';
import type { CallScope, ChimeCredentials, ExternalCallEngine, MattermostCallCredentials, NativeCalls, PcmCallEngine } from '@rocket-vibe/provider-api/calls';
export type { CallScope, MattermostCallCredentials, NativeCalls } from '@rocket-vibe/provider-api/calls';

type Binding={key:string;calls:NativeCalls|null};
const bindings=new WeakMap<RestClient,Binding>(),identities=new WeakMap<RestClient,string>();
let serial=0;
let availabilityByClient=new WeakMap<RestClient,boolean>();

/** A callback belongs to this provider mount, even when the ClientRest object is reused. */
export function setProviderCalls(client:RestClient,calls:NativeCalls|null):()=>void {
  const binding={key:`appels-${++serial}`,calls};bindings.set(client,binding);availabilityByClient.delete(client);
  return()=>{if(bindings.get(client)===binding){bindings.delete(client);availabilityByClient.delete(client);}};
}
/** Ephemeral route scope, containing neither bearer nor participant token. */
export function callContext(client:RestClient):string {
  const bound=bindings.get(client);if(bound)return bound.key;
  let id=identities.get(client);if(!id){id=`client-${++serial}`;identities.set(client,id);}return id;
}
function current(client:RestClient,binding:Binding|undefined,scope:CallScope={}):boolean {
  return bindings.get(client)===binding && scope.alive?.()!==false;
}
function check(client:RestClient,binding:Binding|undefined,scope:CallScope={}):void {
  if(!current(client,binding,scope))throw new Error('call_scope_closed');
  if(client.kind==='vibez'&&!binding?.calls)throw new Error('call_provider_unavailable');
}

const asString = (v: unknown): string | null => (typeof v === 'string' && v !== '' ? v : null);

type StartResponse = { data?: { callId?: unknown } };
type JoinResponse = { url?: unknown };

/**
 * Starts a conference in room `roomId` and returns its `callId`. This call is
 * also what makes the "call started" message appear for every room member:
 * that is how the other party is notified, since mobile ringing
 * (`VideoConf_Mobile_Ringing`) is disabled on the target.
 */
export function finishConference(client: RestClient, id: string, joined: boolean): void {
  void bindings.get(client)?.calls?.finish?.(id, joined).catch(() => {});
}

export async function callMembers(client: RestClient, room: string) {
  const binding = bindings.get(client);
  const people = await binding?.calls?.callMembers?.(room);
  if (!people?.length || !current(client, binding)) throw new Error('call_members_unavailable');
  return people;
}

export async function startConference(client: RestClient, roomId: string,scope:CallScope={}, members?:string[]): Promise<string> {
  const binding=bindings.get(client);check(client,binding,scope);
  if(binding?.calls){
    const id=await binding.calls.start(roomId,scope.membership,()=>current(client,binding,scope),members);
    check(client,binding,scope);return id;
  }
  const r = await client.post<StartResponse>('video-conference.start', { body: { roomId } });
  check(client,binding,scope);
  const callId = asString(r.data?.callId);
  if (callId === null) throw new RestError('The server returned no call id.', 0);
  return callId;
}

/**
 * Provider URL to open to JOIN call `callId` (JWT included if the server
 * requires Jitsi authentication). `state` presets camera/mic on entry; omitted,
 * the provider decides.
 */
export async function joinConference(
  client: RestClient,
  callId: string,
  state?: { cam?: boolean; mic?: boolean },
  scope:CallScope={},
): Promise<string> {
  const binding=bindings.get(client);check(client,binding,scope);
  if(binding?.calls){
    const url=await binding.calls.join(callId,scope,()=>current(client,binding,scope),state);
    check(client,binding,scope);return url;
  }
  const r = await client.post<JoinResponse>('video-conference.join', {
    body: state === undefined ? { callId } : { callId, state },
  });
  check(client,binding,scope);
  const url = asString(r.url);
  if (url === null) throw new RestError('The server returned no call URL.', 0);
  return url;
}

/**
 * The meeting's own address, to share (`video-conference.info`), WITHOUT the
 * query nor the fragment: the URL `join` returns carries the joiner's signed
 * token (`?jwt=`), which must never be handed to someone else. The desktop's
 * `call::meeting_link`. `null` when the provider gives no address.
 */
export async function meetingLink(client: RestClient, callId: string): Promise<string | null> {
  const r = await client.get<{ url?: unknown }>('video-conference.info', { params: { callId } });
  const url = asString(r.url);
  return url === null ? null : withoutToken(url);
}

/**
 * A meeting the voice engine may join natively (Rocket.Chat's Jitsi provider,
 * kChat's kMeet): its URL without query or fragment, and kMeet's `jwt` as the
 * conference token. `null` for anything else: Slack, Teams, Vibez, an http page.
 */
export function nativeJitsi(kind: string, url: string): { meeting: string; token: string | null } | null {
  if (kind !== 'rocketchat' && kind !== 'kchat') return null;
  if (!url.startsWith('https://')) return null;
  const query = url.split('#')[0]?.split('?')[1] ?? '';
  const token = new URLSearchParams(query).get('jwt');
  return { meeting: withoutToken(url), token: token === null || token === '' ? null : token };
}

/** The Chime credentials of a call the voice engine can carry that way (a Slack huddle); `null` for any other. */
export async function nativeChime(client: RestClient, callId: string): Promise<ChimeCredentials | null> {
  const chime = bindings.get(client)?.calls?.chime;
  return chime === undefined ? null : chime(callId);
}

/** Carries this call with its audio on the voice engine as raw PCM (WhatsApp): false when its provider cannot. */
export async function carryNative(client: RestClient, callId: string, engine: PcmCallEngine): Promise<boolean> {
  const carry = bindings.get(client)?.calls?.carryPcm;
  if (carry === undefined) return false;
  await carry(callId, engine);
  return true;
}

/** Whether this account's calls are carried as raw PCM (WhatsApp). */
export function carriesPcm(client: RestClient): boolean {
  return bindings.get(client)?.calls?.carryPcm !== undefined;
}

/** What the voice engine needs to join a Mattermost Calls plugin call itself; `null` for any other call. */
export async function nativeMattermost(client: RestClient, callId: string): Promise<MattermostCallCredentials | null> {
  const mattermost = bindings.get(client)?.calls?.mattermost;
  return mattermost === undefined ? null : mattermost(callId);
}

/** Places this room's call on the voice engine (Teams), or with `join` joins the one running there: false when this room's provider cannot. */
export async function placeNative(client: RestClient, room: string, engine: ExternalCallEngine, join = false): Promise<boolean> {
  const calls = bindings.get(client)?.calls;
  if (calls?.placeExternal === undefined || calls.placeable?.(room) !== true) return false;
  await calls.placeExternal(room, engine, join);
  return true;
}

/** Whether any call of this room, started or joined, is its own one `placeNative` joins (a Teams channel's or meeting's). */
export function joinsInRoomNative(client: RestClient, room: string): boolean {
  return bindings.get(client)?.calls?.joinsInRoom?.(room) === true;
}

/** Whether the call ringing in this room can be answered on the voice engine (Teams). */
export function answerableNative(client: RestClient, room: string): boolean {
  return bindings.get(client)?.calls?.answerable?.(room) === true;
}

/** Answers the call ringing in this room on the voice engine: false when its provider cannot. */
export async function answerNative(client: RestClient, room: string, engine: ExternalCallEngine): Promise<boolean> {
  const calls = bindings.get(client)?.calls;
  if (calls?.answerExternal === undefined || calls.answerable?.(room) !== true) return false;
  await calls.answerExternal(room, engine);
  return true;
}

/** The name of someone in a native call whose provider gives only an id. */
export async function callPersonName(client: RestClient, identity: string): Promise<string | null> {
  const name = bindings.get(client)?.calls?.personName;
  return name === undefined ? null : name(identity);
}

type EngineState = { state: string; room?: string | null; reason?: string | null };

/** Resolves with the voice engine's reason once its call is over, one already hung up included. */
export function callOver(voice: { snapshot(): EngineState; addListener(event: 'change', listener: (now: EngineState) => void): { remove: () => void } }, room?: string): Promise<string | null> {
  return new Promise((resolve) => {
    const told = (now: EngineState) => {
      const replaced = room !== undefined && now.room !== room && now.state !== 'disconnected';
      if (!replaced && now.state !== 'disconnected') return;
      sub.remove();
      resolve(replaced ? 'client_initiated' : now.reason ?? null);
    };
    const sub = voice.addListener('change', told);
    told(voice.snapshot());
  });
}

/** Whether this account's calls are signalled over its live socket (Teams, WhatsApp), which must then outlive the app being in front. */
export function signalledHere(client: RestClient): boolean {
  const calls = bindings.get(client)?.calls;
  return calls?.placeExternal !== undefined || calls?.answerExternal !== undefined || calls?.carryPcm !== undefined;
}

type EngineRoom = { state: string; room?: string | null };

/** Resolves once the voice engine does not hold this call: it ended, another took its place, or it never began. */
export function callGone(voice: { snapshot(): EngineRoom; addListener(event: 'change', listener: (now: EngineRoom) => void): { remove: () => void } }, callId: string): Promise<void> {
  return new Promise((resolve) => {
    const told = (now: EngineRoom) => {
      if (now.state !== 'disconnected' && now.room === callId) return;
      sub.remove();
      resolve();
    };
    const sub = voice.addListener('change', told);
    told(voice.snapshot());
  });
}

/**
 * The room a call belongs to, its chat opened beside it: the room it was opened
 * from, else a Mattermost plugin call's channel (`mmcalls:<channel>`); null when
 * none is known.
 */
export function callRoom(callId: string, rid: string | undefined): string | null {
  if (rid?.startsWith('teams-ring:')) return null;
  if (rid !== undefined && rid !== '') return rid;
  const channel = callId.startsWith('mmcalls:') ? callId.slice('mmcalls:'.length) : '';
  return channel === '' ? null : channel;
}

/**
 * What a native call takes from this side besides the microphone, as the voice
 * engine says: a provider that does not take a camera or a screen (a Slack huddle,
 * a Mattermost plugin without video) shows no button for it.
 */
export function callSends(snapshot: { canCamera?: boolean; canScreen?: boolean } | null): { camera: boolean; screen: boolean } {
  return { camera: snapshot?.canCamera === true, screen: snapshot?.canScreen === true };
}

/** `url` cut before its query or fragment. */
export function withoutToken(url: string): string {
  return url.split(/[?#]/u)[0] ?? url;
}

/**
 * Rocket.Chat availability, MEMOIZED per session client: the probe costs only
 * one call per session, however many rooms are opened.
 *
 * A missing provider (400) is a DEFINITIVE "no" for the session, so memoized.
 * A network failure (`status === 0`) is uncertain, so not memoized: the next
 * room opening retries. When in doubt, return `false`: a missing button beats
 * a button that fails on tap.
 *
 * Vibez checks the current configuration and membership on every probe.
 */
export async function probeCallAvailable(client: RestClient,room?:string,membership?:string|null): Promise<boolean> {
  const binding=bindings.get(client);
  if(binding?.calls || client.kind==='vibez'){
    if(!binding?.calls)return false;
    const available=await binding.calls.available(room,membership);
    return current(client,binding)&&available;
  }
  const memo = availabilityByClient.get(client);
  if (memo !== undefined) return memo;
  try {
    await client.get('video-conference.capabilities');
    if(!current(client,binding))return false;
    availabilityByClient.set(client, true);
    return true;
  } catch (e) {
    // A 401 says nothing about video conferencing, it says the session is over.
    // Memoizing it turned the call button off for the life of the process, even
    // after a successful reconnection, and no gesture got out of it.
    if (current(client,binding) && e instanceof RestError && e.status >=400 && e.status<500 && e.status!==429 && !isTokenRejected(e)) {
      availabilityByClient.set(client, false);
    }
    return false;
  }
}

/** Session end / server change: the verdict belongs to one account. */
export function forgetCallAvailability(): void {
  availabilityByClient=new WeakMap();
}

/**
 * SYNCHRONOUS read of the memo, without probing: `false` while unknown (same
 * cautious default as the probe). Pins the "Call" button's presence from the
 * first frame when the probe has already run (preloaded profile).
 */
export function memoizedCallAvailable(client: RestClient): boolean {
  const calls=bindings.get(client)?.calls;
  if(calls || client.kind==='vibez')return calls?.memo()??false;
  return availabilityByClient.get(client) ?? false;
}

type InfoResponse = {
  rid?: unknown;
  status?: unknown;
  endedAt?: unknown;
  createdBy?: { _id?: unknown; name?: unknown; username?: unknown };
  users?: { _id?: unknown }[];
};
/** Rocket.Chat's `VideoConferenceStatus.EXPIRED`: this and above (ended, declined) no longer ring. */
const STATUS_EXPIRED = 2;

/**
 * The server's record of a ringing call (`lib/callRing.ts`): Rocket.Chat's
 * `video-conference.info`. `null` for a provider whose call post is the record
 * (kChat). Throws when the server knows no such call.
 */
export async function conferenceCheck(client: RestClient, callId: string): Promise<CallCheck | null> {
  if (bindings.get(client)?.calls) return null;
  if (client.kind === 'vibez') throw new Error('call_provider_unavailable');
  const r = await client.get<InfoResponse>('video-conference.info', { params: { callId } });
  const rid = asString(r.rid);
  const callerId = asString(r.createdBy?._id);
  if (rid === null || callerId === null) throw new RestError('The server returned no call.', 0);
  const status = typeof r.status === 'number' ? r.status : 0;
  return {
    rid,
    callerId,
    callerName: asString(r.createdBy?.name) ?? asString(r.createdBy?.username),
    over: r.endedAt != null || status >= STATUS_EXPIRED,
    joined: (r.users ?? []).map(u => asString(u._id)).filter((id): id is string => id !== null),
  };
}

/**
 * Declines a ringing call. kChat: its `decline`. Rocket.Chat: `cancel`, which
 * only its licensed direct calls accept; a refusal is the caller's to ignore.
 */
export async function declineConference(client: RestClient, callId: string): Promise<void> {
  const calls = bindings.get(client)?.calls;
  if (calls) {
    await calls.decline?.(callId);
    return;
  }
  await client.post('video-conference.cancel', { body: { callId } });
}
