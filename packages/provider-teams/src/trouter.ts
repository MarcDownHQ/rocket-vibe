/**
 * Teams' Trouter connection behind the `Listener` contract. `connect`
 * allocates an endpoint, opens its socket.io 0.9 socket and authenticates it,
 * then registers the endpoint so every conversation's chat events arrive:
 * nothing is subscribed per room. Each pushed request is answered and
 * acknowledged, or Trouter delivers it again. Mirrors
 * `crates/rv-teams/src/live.rs` and `frames.rs`.
 */

import type { DdpEvent, DdpState, WebSocketLike } from '@rocket-vibe/provider-api/ddp';
import type { Listener } from '@rocket-vibe/provider-api/provider';
import { TeamsError, retryAfter, type TeamsTokens } from './auth.ts';
import { jsonOfBase64, pushedBody, pushedHeader } from './gzip.ts';
import { presenceEvents, presenceRows } from './presence.ts';
import { acceptanceReply, answeringOf, type TeamsAnswering } from './calling.ts';

type Doc = Record<string, unknown>;

export type Frame =
  | { kind: 'connect' }
  | { kind: 'heartbeat' }
  | { kind: 'event'; name: string; ack: string | null }
  | { kind: 'request'; envelope: Doc; ack: string | null }
  | { kind: 'other' };

/** A socket.io 0.9 frame, `type:id:endpoint:data`. */
export function parseFrame(text: string): Frame {
  const parts = text.split(':');
  const type = parts[0], id = (parts[1] ?? '').replace(/\+$/, ''), data = parts.slice(3).join(':');
  const json = (): Doc | null => {
    try {
      const value = JSON.parse(data) as unknown;
      return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Doc) : null;
    } catch {
      return null;
    }
  };
  switch (type) {
    case '1': return { kind: 'connect' };
    case '2': return { kind: 'heartbeat' };
    case '5': {
      const name = json()?.name;
      return typeof name === 'string' ? { kind: 'event', name, ack: id || null } : { kind: 'other' };
    }
    case '3': {
      const envelope = json();
      return envelope ? { kind: 'request', envelope, ack: id || null } : { kind: 'other' };
    }
    default: return { kind: 'other' };
  }
}

export const HEARTBEAT = '2::';

/** Trouter's acknowledgement of a `trouter.message_loss` event, with the event's own arguments; unacknowledged, it comes back. Mirrors `frames::processed_message_loss`. */
export function processedMessageLossFrame(text: string): string | null {
  try {
    const event = JSON.parse(text.split(':').slice(3).join(':')) as unknown;
    if (typeof event !== 'object' || event === null || (event as Doc).name !== 'trouter.message_loss') return null;
    return `5:::${JSON.stringify({ name: 'trouter.processed_message_loss', args: (event as Doc).args })}`;
  } catch {
    return null;
  }
}

/** The socket's activity, as Teams' web app reports it. Mirrors `frames::user_activity`. */
export function activityFrame(active: boolean, cv: string): string {
  return `5:::${JSON.stringify({ name: 'user.activity', args: [{ state: active ? 'active' : 'inactive', cv }] })}`;
}

export function authenticateFrame(skype: string, connectParams: Doc): string {
  return `5:::${JSON.stringify({ name: 'user.authenticate', args: [{ headers: { 'X-Skypetoken': skype }, connectparams: connectParams }] })}`;
}

/** The answer a pushed request expects, matched to it by the headers it came with. */
export function replyFrame(envelope: Doc): string | null {
  if (envelope.id === undefined) return null;
  const headers: Record<string, string> = {
    'trouter-request': pushedHeader(envelope, 'trouter-request') ?? JSON.stringify({ id: envelope.id, src: 'rv' }),
    'trouter-client': '{"cd":0}',
  };
  const cv = pushedHeader(envelope, 'MS-CV');
  if (cv) headers['MS-CV'] = `${cv}.0`;
  for (const name of ['X-Microsoft-Skype-Chain-ID', 'X-Microsoft-Skype-Message-ID', 'trouter-is-broadcast']) {
    const value = pushedHeader(envelope, name);
    if (value) headers[name] = value;
  }
  const body = acceptanceReply(envelope);
  if (body) headers['Content-Type'] = 'application/json';
  return `3:::${JSON.stringify({ id: envelope.id, status: 200, headers, body })}`;
}

/** A pushed request's chat event: its resource type and resource, the conversation link kept on it. */
export function chatEvent(envelope: Doc): { name: string; resource: Doc } | null {
  const doc = pushedBody(envelope);
  const name = doc?.resourceType, resource = doc?.resource;
  if (typeof name !== 'string' || typeof resource !== 'object' || resource === null) return null;
  const out = { ...(resource as Doc) };
  if (out.conversationLink === undefined && typeof doc!.resourceLink === 'string') {
    out.conversationLink = doc!.resourceLink.split('/messages/')[0];
  }
  return { name, resource: out };
}

/** A call pushed to the calling registration (`SkypeSpacesWeb`): `evt` 107
 *  rings, the conversation events after it (115 joined elsewhere, 116 over)
 *  end whichever Teams call rings. Mirrors `call_push` in
 *  `crates/rv-teams/src/frames.rs`. */
export type CallPush =
  | { kind: 'ring'; callId: string; callerMri: string; callerName: string | null; reject: string | null; multiParty: boolean; thread: string | null;
      /** What answering it here takes, when the push carries it. */
      answer: TeamsAnswering | null }
  /** The call `callId` names, else whichever rings, was taken elsewhere or is over; `conversation` is the one that ended. */
  | { kind: 'moved'; answeredElsewhere?: boolean; callId: string | null; conversation: string | null };

/** The presence changes pushed to the chat registration's
 *  `unifiedPresenceService` path: `{presence: [{mri, presence: {availability}}]}`. */
export function presencePush(envelope: Doc): Doc[] | null {
  const url = typeof envelope.url === 'string' ? envelope.url.replace(/\/+$/, '') : '';
  if (!url.endsWith('/unifiedPresenceService')) return null;
  const presence = pushedBody(envelope)?.presence;
  return Array.isArray(presence) ? (presence as Doc[]) : null;
}

/** Where Unified Presence pushes for the registration at `surl`. */
export function presenceUri(surl: string): string {
  return `${surl.replace(/\/+$/, '')}/unifiedPresenceService`;
}

/** The `DdpEvent` collection a call push is emitted on. */
export const CALL_COLLECTION = 'teams-call';
/** A push to a callback of a call this client placed. */
export const CALL_AGENT_COLLECTION = 'teams-call-agent';

export const CALL_APP = { appId: 'SkypeSpacesWeb', templateKey: 'SkypeSpacesWeb_2.6' };
export const CHAT_APP = { appId: 'TeamsCDLWebWorker', templateKey: 'TeamsCDLWebWorker_2.6' };

export function registration(id: string, surl: string, app: { appId: string; templateKey: string }, ttl = 3600): Doc {
  return {
    clientDescription: { appId: app.appId, aesKey: '', languageId: 'en-US', platform: 'chrome', templateKey: app.templateKey, platformUIVersion: '49/26.10.0.0' },
    registrationId: id,
    nodeId: '',
    transports: { TROUTER: [{ context: '', path: surl, ttl: Math.min(3600, ttl) }] },
  };
}

export function callPush(envelope: Doc): CallPush | null {
  const doc = pushedBody(envelope);
  const text = (v: unknown) => (typeof v === 'string' && v !== '' ? v : null);
  if (doc?.evt === 115 || doc?.evt === 116) {
    const about = typeof doc.cp === 'string' ? jsonOfBase64(doc.cp) : null;
    return { kind: 'moved', answeredElsewhere: doc.evt === 115, callId: text(about?.correlationId), conversation: doc.evt === 116 ? text(about?.conversationController) : null };
  }
  const described = doc?.gp ?? doc?.cp;
  if (doc?.evt !== 107 || typeof described !== 'string') return null;
  const gp = jsonOfBase64(described);
  const call = gp?.callNotification as Doc | undefined;
  const from = call?.from as Doc | undefined;
  const callId = text((gp?.debugContent as Doc | undefined)?.callId);
  const callerMri = text(from?.id);
  if (!callId || !callerMri) return null;
  const reject = text((call?.links as Doc | undefined)?.reject);
  return {
    kind: 'ring',
    callId,
    callerMri,
    callerName: text(from?.displayName),
    reject: reject?.startsWith('https://') ? reject : null,
    multiParty: (gp?.conversationInvitation as Doc | undefined)?.isMultiParty === true,
    thread: threadIn(gp?.groupContext),
    answer: answeringOf(gp),
  };
}

/** The `callEnd` a decline sends to the ring's `reject` link. */
export const DECLINE_BODY = { callEnd: { code: 603, subCode: 0, phrase: 'CallEndReasonLocalUserInitiated', resultCategories: ['Success'] } };

function threadIn(value: unknown): string | null {
  if (typeof value === 'string') return value.startsWith('19:') && value.includes('@thread') ? value : null;
  if (Array.isArray(value)) {
    for (const item of value) { const found = threadIn(item); if (found) return found; }
    return null;
  }
  if (typeof value === 'object' && value !== null) return threadIn(Object.values(value));
  return null;
}

/** An `https` URL on one of Trouter's hosts. */
export function trouterUrl(raw: unknown): URL | null {
  if (typeof raw !== 'string') return null;
  let url: URL;
  try { url = new URL(raw); } catch { return null; }
  return url.protocol === 'https:' && !url.username && url.hostname.toLowerCase().endsWith('.trouter.teams.microsoft.com') ? url : null;
}

export function endpointId(random: (n: number) => Uint8Array = (n) => globalThis.crypto.getRandomValues(new Uint8Array(n))): string {
  const b = random(16);
  b[6] = (b[6]! & 0x0f) | 0x40;
  b[8] = (b[8]! & 0x3f) | 0x80;
  const hex = [...b].map((x) => x.toString(16).padStart(2, '0')).join('');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export type Expand = (name: string, resource: Doc) => Promise<DdpEvent[]>;
export type CreateSocket = (url: string, headers: Record<string, string>) => WebSocketLike;
export type TrouterOptions = {
  fetch?: typeof fetch;
  createSocket?: CreateSocket;
  timeoutMs?: number;
  /** Presence read again now and then, Teams pushing only for the people subscribed. */
  refreshPresence?: () => Promise<DdpEvent[]>;
  /** Declares the chat registration as a presence endpoint (`announceEndpoint`). */
  announce?: (registration: string, online: boolean) => Promise<void>;
  /** Spreads the calls socket's attempts, between 0 and 1. */
  random?: () => number;
};

const clientInfo = (ua: string) => JSON.stringify({ cv: '2026.10.0.1', ua, hr: '', v: '1415/26.10.0.0' });
/** Trouter closes a socket that sends nothing for its 70 s heartbeat timeout and pushes no heartbeat of its own: the client sends one this often, answered by a noop. */
const HEARTBEAT_EVERY_MS = 30_000;
const SILENCE_MS = 100_000;
/** How long a socket asked to prove itself may stay silent after a heartbeat. */
const PROOF_MS = 4000;
const REGISTER_EVERY_MS = 40 * 60_000;
/** How long before a registration's end its renewal gives up. */
const RENEWAL_MARGIN_MS = 60_000;
const RENEWAL_WAIT_MS = 5_000;
const RENEWAL_WAIT_MAX_MS = 120_000;
const PRESENCE_EVERY_MS = 120_000;
/** How long the calls socket waits before connecting again after a loss, each up to a fifth longer and the first one anything up to itself. */
const CALLS_RETRY_MS = [1000, 2000, 4000, 8000, 15_000, 30_000];
/** How long the calls socket holds before its next loss counts as a first one. */
const CALLS_STEADY_MS = 60_000;
/** How long calls may be out of reach before it is said. */
const UNREACHED_MS = 30_000;
/** How long before its end a calls socket is replaced. */
const HANDOVER_MS = 60_000;
/** How long a replaced socket stays for what was already on its way. */
const RETIRING_MS = 1000;
/** How often an endpoint kept online says it is active again (Unified Presence turns one Away after ~5 min). */
const ACTIVITY_EVERY_MS = 150_000;

/** The wait before renewing again a registration that has `left` to live; null when that would outlive it. */
export function renewalPause(asked: number | null, wait: number, left: number): number | null {
  const pause = Math.max(wait, (asked ?? 0) * 1000);
  return pause + RENEWAL_MARGIN_MS < left ? pause : null;
}

export function callsPause(failures: number, random: number): number {
  const wait = CALLS_RETRY_MS[Math.min(failures, CALLS_RETRY_MS.length - 1)]!;
  return failures === 0 ? wait * random : wait * (1 + random / 5);
}

function deferred(): { promise: Promise<void>; resolve: () => void } {
  let resolve = () => {};
  const promise = new Promise<void>((r) => { resolve = r; });
  return { promise, resolve };
}

/** The chat socket; calls ring on a second socket of their own, which it
 *  opens once registered and keeps through its own losses: since December 2026 a calling registration
 *  on the chat socket's path silences its chat pushes. */
export class TeamsTrouter implements Listener {
  state: DdpState = 'closed';
  private readonly app: { appId: string; templateKey: string };
  private readonly options: TrouterOptions;
  /** The calls socket, what is taking over from it, and every one still open. */
  private calls: TeamsTrouter | null = null;
  private nextCalls: TeamsTrouter | null = null;
  private readonly callSockets = new Set<TeamsTrouter>();
  private callsWanted = false;
  private callsFailures = 0;
  private callsSince: number | null = null;
  private callsRetry: ReturnType<typeof setTimeout> | null = null;
  private unreached: ReturnType<typeof setTimeout> | null = null;
  private lost = false;
  private readonly lostListeners = new Set<() => void>();
  /** Called when a calls socket is about to end. */
  private ending: (() => void) | null = null;
  private readonly tokens: TeamsTokens;
  private readonly expand: Expand;
  private readonly fetcher: typeof fetch;
  private readonly createSocket: CreateSocket;
  private readonly timeoutMs: number;
  private readonly refreshPresence: (() => Promise<DdpEvent[]>) | null;
  private readonly announce: ((registration: string, online: boolean) => Promise<void>) | null;
  /** Whether this connection holds my status online ("Keep my status online"). */
  private keepOnline = true;
  private ws: WebSocketLike | null = null;
  /** The chat registration's push path and id, where presence subscriptions point. */
  private route: { uri: string; registration: string } | null = null;
  private readonly listeners = new Set<(event: DdpEvent) => void>();
  private readonly lossListeners = new Set<() => void>();
  private readonly upListeners = new Set<(up: boolean) => void>();
  private chain: Promise<void> = Promise.resolve();
  private closedOnPurpose = false;
  private lastTraffic = 0;
  private timers: ReturnType<typeof setInterval>[] = [];
  private expiry?: ReturnType<typeof setTimeout>;
  private handover?: ReturnType<typeof setTimeout>;
  private renewal?: ReturnType<typeof setTimeout>;
  private armed = deferred();
  private proof: Promise<boolean> | null = null;
  private proven: (alive: boolean) => void = () => {};

  private readonly epid: string;

  constructor(tokens: TeamsTokens, expand: Expand, options: TrouterOptions = {}, app = CHAT_APP, epid = endpointId()) {
    this.app = app;
    this.epid = epid;
    this.options = options;
    this.tokens = tokens;
    this.expand = expand;
    this.fetcher = options.fetch ?? fetch;
    this.createSocket = options.createSocket ?? ((url, headers) =>
      new (WebSocket as unknown as new (u: string, p: undefined, o: { headers: Record<string, string> }) => WebSocketLike)(url, undefined, { headers }));
    this.timeoutMs = options.timeoutMs ?? 15_000;
    this.refreshPresence = options.refreshPresence ?? null;
    this.announce = options.announce ?? null;
  }

  private get chat(): boolean {
    return this.app === CHAT_APP;
  }

  /** Whether calls have been out of this account's reach for a while. */
  callsLost(): boolean {
    return this.lost;
  }

  onCallsLost(listener: () => void): () => void {
    this.lostListeners.add(listener);
    return () => this.lostListeners.delete(listener);
  }

  private callSocket(epid?: string): TeamsTrouter {
    const socket = new TeamsTrouter(this.tokens, this.expand, { ...this.options, refreshPresence: undefined, announce: undefined }, CALL_APP, epid);
    socket.onEvent((event) => this.emit(event));
    socket.onLoss(() => {
      this.callSockets.delete(socket);
      if (this.calls !== socket) return;
      this.reached(false);
      if (this.nextCalls === null) this.retryCalls();
    });
    socket.ending = () => void this.replaceCalls(socket);
    this.callSockets.add(socket);
    return socket;
  }

  private startCalls(): void {
    if (this.callsRetry) clearTimeout(this.callsRetry);
    this.callsRetry = null;
    if (!this.callsWanted || this.nextCalls !== null || (this.calls !== null && this.calls.state !== 'closed')) return;
    const calls = this.calls = this.callSocket(this.calls?.epid);
    this.reached(false);
    void calls.connect().then(() => {
      if (this.calls !== calls) return;
      this.callsSince = Date.now();
      this.reached(true);
    }, () => {
      this.callSockets.delete(calls);
      if (this.calls === calls) this.retryCalls();
    });
  }

  private retryCalls(): void {
    if (this.callsRetry || !this.callsWanted) return;
    if (this.callsSince !== null && Date.now() - this.callsSince >= CALLS_STEADY_MS) this.callsFailures = 0;
    this.callsSince = null;
    const pause = callsPause(this.callsFailures++, (this.options.random ?? Math.random)());
    this.callsRetry = setTimeout(() => this.startCalls(), pause);
  }

  /** Opens and registers the next calls socket before the one about to end closes. */
  private async replaceCalls(ending: TeamsTrouter): Promise<void> {
    if (this.calls !== ending || this.nextCalls !== null || ending.state !== 'authenticated') return;
    // Renewed while its successor registers, the old address could be the one kept.
    clearTimeout(ending.renewal);
    const next = this.nextCalls = this.callSocket(ending.epid);
    const opened = await next.connect().then(() => true, () => false);
    if (this.nextCalls !== next) return;
    this.nextCalls = null;
    if (opened) {
      this.calls = next;
      this.reached(true);
      setTimeout(() => { this.callSockets.delete(ending); ending.close(); }, RETIRING_MS);
      return;
    }
    this.callSockets.delete(next);
    if (ending.state === 'authenticated') setTimeout(() => void this.replaceCalls(ending), RENEWAL_WAIT_MS);
    else this.retryCalls();
  }

  private stopCalls(): void {
    this.callsWanted = false;
    if (this.callsRetry) clearTimeout(this.callsRetry);
    this.callsRetry = this.nextCalls = this.callsSince = null;
    this.callsFailures = 0;
    for (const socket of this.callSockets) socket.close();
    this.callSockets.clear();
    this.reached(true);
  }

  private reached(up: boolean): void {
    if (!up) {
      this.unreached ??= setTimeout(() => this.sayLost(true), UNREACHED_MS);
      return;
    }
    if (this.unreached) clearTimeout(this.unreached);
    this.unreached = null;
    this.sayLost(false);
  }

  private sayLost(lost: boolean): void {
    if (this.lost === lost) return;
    this.lost = lost;
    for (const listener of [...this.lostListeners]) listener();
  }

  /** Turns "Keep my status online" on or off, said on the socket at once. */
  setKeepOnline(on: boolean): void {
    this.keepOnline = on;
    if (this.state === 'authenticated' && this.chat) {
      this.send(activityFrame(on, endpointId()));
      if (this.route) void this.announce?.(this.route.registration, on).catch(() => {});
    }
  }

  /** Where presence subscriptions point, once the socket is registered. */
  presenceRoute(): { uri: string; registration: string } | null {
    return this.route;
  }

  onEvent(listener: (event: DdpEvent) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  onLoss(listener: () => void): () => void {
    this.lossListeners.add(listener);
    return () => this.lossListeners.delete(listener);
  }

  /** Tells each loss and return of the socket, a renewal's included. */
  onUp(listener: (up: boolean) => void): () => void {
    this.upListeners.add(listener);
    return () => this.upListeners.delete(listener);
  }

  subscribe(): () => void {
    return () => {};
  }

  armedSubscriptions(): Promise<void> {
    return this.armed.promise;
  }

  reset(): void {}

  /** Whether Trouter still answers, a heartbeat sent now: a silent socket is closed, to be replaced at once. The calls sockets prove themselves too. */
  checkAlive(): Promise<boolean> {
    for (const socket of this.callSockets) void socket.checkAlive();
    if (this.state !== 'authenticated') return Promise.resolve(false);
    return this.proof ??= new Promise((resolve) => {
      const { ws } = this;
      const timer = setTimeout(() => {
        this.proven(false);
        if (this.ws !== ws) return;
        ws?.close();
        this.cleanUp();
      }, PROOF_MS);
      this.proven = (alive) => {
        clearTimeout(timer);
        this.proof = null;
        this.proven = () => {};
        resolve(alive);
      };
      this.send(HEARTBEAT);
    });
  }

  async connect(): Promise<void> {
    if (this.state !== 'closed') throw new TeamsError('already_connected');
    this.state = 'connecting';
    this.closedOnPurpose = false;
    this.armed = deferred();
    try {
      await this.open();
    } catch (e) {
      this.cleanUp(true);
      throw e;
    }
  }

  /** A request with the Skype token, asked for anew once when it is refused. */
  private async signed(request: (skype: string) => Promise<Response>, failed: string): Promise<{ response: Response; skype: string }> {
    for (let again = false; ; again = true) {
      const { skype } = await this.tokens.chat();
      const response = await request(skype);
      if (response.ok) return { response, skype };
      const refused = response.status === 401 || response.status === 403;
      if (!refused || again) throw new TeamsError(failed, response.status, retryAfter(response));
      this.tokens.forgetSkype(skype);
    }
  }

  private async open(): Promise<void> {
    const { routes } = await this.tokens.chat();
    const base = trouterUrl(routes.trouter);
    if (!base) throw new TeamsError('trouter_route');
    const epid = this.epid;
    const allocate = new URL('/v4/a', base);
    allocate.searchParams.set('epid', epid);
    const info = clientInfo(this.chat ? 'TeamsCDL' : 'SkypeSpaces');
    allocate.searchParams.set('tc', info);
    const answer = await this.signed((skype) => this.fetcher(allocate.href, { method: 'POST', headers: { 'X-Skypetoken': skype, 'content-type': 'text/plain' } }), 'trouter_allocate');
    const allocated = (await answer.response.json()) as Doc;
    const seconds = Number(allocated.ttl);
    const expires = Number.isSafeInteger(seconds) && seconds > 0 ? Date.now() + seconds * 1000 : Infinity;
    const socketio = trouterUrl(allocated.socketio), surl = trouterUrl(allocated.surl);
    const params = (allocated.connectparams ?? {}) as Doc;
    if (!socketio || !surl) throw new TeamsError('trouter_allocate');
    const query = new URLSearchParams();
    for (const [k, v] of Object.entries(params)) if (typeof v === 'string') query.set(k, v);
    query.set('v', 'v4');
    query.set('tc', info);
    query.set('timeout', '40');
    query.set('auth', 'true');
    query.set('epid', epid);
    query.set('cor_id', endpointId());
    query.set('con_num', `${Date.now()}_1`);
    const handshake = new URL('socket.io/1/', socketio);
    handshake.search = query.toString();
    const { response: opened, skype } = await this.signed((token) => this.fetcher(handshake.href, { headers: { 'X-Skypetoken': token } }), 'trouter_handshake');
    const sid = (await opened.text()).split(':')[0] ?? '';
    if (!/^[A-Za-z0-9_-]+$/.test(sid)) throw new TeamsError('trouter_handshake');
    if (this.closedOnPurpose) throw new TeamsError('cancelled');
    const socket = new URL(`socket.io/1/websocket/${sid}`, socketio);
    socket.protocol = 'wss:';
    socket.search = query.toString();
    const ws = this.createSocket(socket.href, { 'X-Skypetoken': skype });
    this.ws = ws;
    this.state = 'connected';
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => reject(new TeamsError('trouter_timeout')), this.timeoutMs);
      ws.onmessage = (e) => {
        if (typeof e.data !== 'string') return;
        const loss = processedMessageLossFrame(e.data);
        if (loss) ws.send(loss);
        else if (parseFrame(e.data).kind === 'connect') {
          clearTimeout(timer);
          ws.send(authenticateFrame(skype, params));
          resolve();
        }
      };
      ws.onerror = () => { clearTimeout(timer); reject(new TeamsError('trouter_failed')); };
      ws.onclose = () => { clearTimeout(timer); reject(new TeamsError('trouter_closed')); };
    });
    let lost = false;
    ws.onmessage = (e) => { if (typeof e.data === 'string') this.receive(e.data); };
    ws.onclose = ws.onerror = () => { lost = true; };
    let ends = await this.register(epid, surl.href, expires);
    if (this.closedOnPurpose) throw new TeamsError('cancelled');
    if (lost || this.ws !== ws) throw new TeamsError('trouter_closed');
    ws.onclose = () => this.cleanUp();
    ws.onerror = () => { ws.close(); this.cleanUp(); };
    this.lastTraffic = Date.now();
    this.state = 'authenticated';
    for (const fn of [...this.upListeners]) fn(true);
    this.armed.resolve();
    if (this.chat) {
      this.send(activityFrame(this.keepOnline, endpointId()));
      this.timers.push(setInterval(() => {
        if (this.keepOnline) this.send(activityFrame(true, endpointId()));
      }, ACTIVITY_EVERY_MS));
    }
    if (Number.isFinite(expires) && expires - Date.now() <= 2_147_483_647) {
      this.expiry = setTimeout(() => {
        if (this.ws === ws) { ws.close(); this.cleanUp(); }
      }, Math.max(0,expires - Date.now()));
    }
    this.timers.push(setInterval(() => {
      if (Date.now() >= expires || Date.now() - this.lastTraffic > SILENCE_MS) { this.ws?.close(); this.cleanUp(); }
      else this.send(HEARTBEAT);
    }, HEARTBEAT_EVERY_MS));
    const renew = async (wait: number): Promise<void> => {
      try {
        ends = await this.register(epid, surl.href, expires);
        if (this.ws === ws) renewIn(Math.min(REGISTER_EVERY_MS, Math.max(0, ends - Date.now()) * 2 / 3), RENEWAL_WAIT_MS);
      } catch (e) {
        if (this.ws !== ws) return;
        const pause = renewalPause(e instanceof TeamsError ? e.retryAfter : null, wait, ends - Date.now());
        if (pause !== null) renewIn(pause, Math.min(wait * 2, RENEWAL_WAIT_MAX_MS));
        else { ws.close(); this.cleanUp(); }
      }
    };
    const renewIn = (ms: number, wait: number) => {
      clearTimeout(this.renewal);
      this.renewal = setTimeout(() => void renew(wait), ms);
    };
    renewIn(Math.min(REGISTER_EVERY_MS, Math.max(0, ends - Date.now()) * 2 / 3), RENEWAL_WAIT_MS);
    const refresh = this.refreshPresence;
    if (refresh) {
      this.timers.push(setInterval(() => {
        if (this.keepOnline) void this.announce?.(epid, true).catch(() => {});
        void refresh().then((events) => { if (this.state !== 'closed') for (const e of events) this.emit(e); }).catch(() => {});
      }, PRESENCE_EVERY_MS));
    }
    if (this.chat) {
      this.callsWanted = true;
      this.startCalls();
    } else if (Number.isFinite(expires)) {
      const left = expires - Date.now();
      this.handover = setTimeout(() => this.ending?.(), Math.min(left - Math.min(HANDOVER_MS, left / 2), 2_147_483_647));
    }
  }

  /** This socket's chat events, or calls, under its endpoint id as the web app
   *  registers them; answers when the registration ends. */
  private async register(epid: string, surl: string, expires: number): Promise<number> {
    const ttl = Math.min(3600, Math.floor((expires - Date.now()) / 1000));
    if (ttl < 1) throw new TeamsError('trouter_register');
    const ends = Date.now() + ttl * 1000;
    const { registrar } = (await this.tokens.chat()).routes;
    if (!registrar) throw new TeamsError('trouter_register');
    await this.signed((skype) => this.fetcher(registrar, {
      method: 'POST',
      headers: { 'X-Skypetoken': skype, 'content-type': 'application/json' },
      body: JSON.stringify(registration(epid, surl, this.app, ttl)),
    }), 'trouter_register');
    if (this.chat) {
      this.route = { uri: presenceUri(surl), registration: epid };
      void this.announce?.(epid, this.keepOnline).catch(() => {});
    }
    return ends;
  }

  private send(text: string): void {
    try { this.ws?.send(text); } catch { /* the close handler cleans up */ }
  }

  private receive(text: string): void {
    this.lastTraffic = Date.now();
    this.proven(true);
    const frame = parseFrame(text);
    switch (frame.kind) {
      case 'heartbeat':
        this.send(HEARTBEAT);
        return;
      case 'event':
        if (frame.ack) this.send(`6:::${frame.ack}`);
        if (frame.name === 'trouter.message_loss') {
          const loss = processedMessageLossFrame(text);
          if (loss) this.send(loss);
          this.ws?.close();
          this.cleanUp();
        }
        return;
      case 'request': {
        const reply = replyFrame(frame.envelope);
        if (reply) this.send(reply);
        if (frame.ack) this.send(`6:::${frame.ack}`);
        if (typeof frame.envelope.url === 'string' && frame.envelope.url.includes('/callAgent/')) {
          this.emit({ collection: CALL_AGENT_COLLECTION, eventKey: '', args: [frame.envelope] });
          return;
        }
        const pushed = presencePush(frame.envelope);
        if (pushed) {
          for (const e of presenceEvents(presenceRows(pushed))) this.emit(e);
          return;
        }
        const event = chatEvent(frame.envelope);
        if (!event) {
          const call = callPush(frame.envelope);
          if (call) this.emit({ collection: CALL_COLLECTION, eventKey: '', args: [call] });
          return;
        }
        this.chain = this.chain
          .then(() => this.expand(event.name, event.resource))
          .then((events) => { if (this.state !== 'closed') for (const e of events) this.emit(e); })
          .catch(() => { /* a lost event comes back with the next catch-up */ });
        return;
      }
      default:
        return;
    }
  }

  private emit(event: DdpEvent): void {
    for (const listener of [...this.listeners]) {
      try { listener(event); } catch { /* one throwing listener does not silence the others */ }
    }
  }

  close(): void {
    this.closedOnPurpose = true;
    this.stopCalls();
    this.ws?.close();
    this.cleanUp();
  }

  private cleanUp(silent = false): void {
    if (this.state === 'closed' && this.ws === null) return;
    const established = this.state === 'authenticated';
    clearTimeout(this.expiry);
    clearTimeout(this.handover);
    clearTimeout(this.renewal);
    for (const t of this.timers) clearInterval(t);
    this.timers = [];
    this.route = null;
    if (this.ws) {
      this.ws.onopen = null;
      this.ws.onmessage = null;
      this.ws.onclose = null;
      this.ws.onerror = null;
    }
    this.ws = null;
    this.state = 'closed';
    this.proven(false);
    if (established) for (const fn of [...this.upListeners]) fn(false);
    this.armed.resolve();
    if (established && !this.closedOnPurpose && !silent) for (const fn of [...this.lossListeners]) fn();
  }
}
