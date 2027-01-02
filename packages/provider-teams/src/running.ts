/**
 * A Teams call as it runs: placed, joined or answered on the voice engine, then
 * its pushes, its media's negotiations, who is in it, and the call that takes
 * its place when it is merged or transferred. Mirrors `teams_call.rs` and
 * `teams_call/running.rs` in rv-core; brain/architecture/native-calls.
 */
import { candidates, outcome, type By, type CallRecord } from '@rocket-vibe/provider-api/callRecord';
import { CALL_LEFT, leftHere, type ExternalCallEngine, type IceServer, type ScreenWish, type ShareEnd } from '@rocket-vibe/provider-api/calls';

import {
  acceptBody, acknowledgeBody, answerNegotiationBody, askUnmuteBody, attachBody, attached, callPushEvent, cameraCapabilitiesBody, conversationLink, dataStream, describeMedia, endReason,
  endpointMetadataBody, ECHO_BOT, EPCONV, fromMediaServer, isCallCallback, joinMeetingBody, joinMeetingCallBody, KEEP_ALIVE_BODY, Layout, leaveBody, legLinksOf, mediaDescriptions, microphoneStateBody,
  modalities, negotiationFailureBody, nextSubscription, NO_LINKS, NOT_SENDING, notificationLinksBody, offerIn, onHold, ownMid, ownStream, placeCallBody, placeTransferredBody, plainAnswer, plainOffer,
  registerOnLegBody, relayServers, ringingBody, remoteVideos, renegotiateBody, RosterOrder, sameConversation, screenSharerBody, sendingSteps, startChannelCallBody, takeLinks, teamsAnswer, teamsOffer, transferCompletedBody,
  TRANSFER_ACCEPTED, TRANSFER_FAILED, TRANSFER_UNANSWERED, updateMediaDescriptionsBody, videoSlots,
  type Caller, type CallPushEvent, type Doc, type LegLinks, type MeetingJoin, type Renewal, type RosterChange, type Sending, type TeamsAnswering, type TeamsOffer, type Transfer,
} from './calling.ts';
import { Channel, Inbox, LABEL as DATA_LABEL, Routing, Watch, Wished, wishesOf, type Received, type Request, type Source } from './datachannel.ts';
import { HoldSession } from './holdControl.ts';
import { isBot } from './translate.ts';

/** How long a placed call rings before this side gives up, should Teams never say. */
const RINGING_MS = 90_000;
/** How long after its answer a call is told over by its own pushes alone: the push that follows an answer may name its conversation too. */
const SETTLED_MS = 5000;
/** The receive-only video sections a group call offers besides this side's camera and screen sections: four cameras and a shared screen in all. */
const GROUP_RECEIVERS = 3;
/** How often the socket's route, and what is due again, are looked at. */
const CHECK_MS = 2000;
/** How long a refused address waits before it is told again. */
const TELL_AGAIN_MS = [1000, 2000, 4000, 8000, 15_000];
/** What one of Teams' two sides of a call is still to be told. */
type Telling = { at: number | null; failures: number };
const NOTHING_TO_TELL: Telling = { at: null, failures: 0 };
/** How long Teams may take to answer an offer of this side's before it is taken back. */
const ANSWER_MS = 35_000;
/** How long an offer goes out again while Teams has another negotiation running or answers nothing: its desktop client was seen refusing for 50 s. */
const PATIENCE_MS = 90_000;
/** The waits between those, the last one for good, after a short first one. */
const AGAIN_MS = [2000, 4000, 8000, 10_000];
/** Whose a video is when the call knows nobody by an id. */
const SOMEONE = 'other';
const DESCRIPTION_CONFLICTS = 5;
const DESCRIPTION_WINDOW_MS = 30_000;
/** How long a share may wait for the address it is announced at. */
const ANNOUNCING_MS = 5000;
/** How long the roster may take to show a share Teams accepted: what it tells of someone else's until then may be older than this side's. */
const LISTING_MS = 5000;
/** How often each state of the microphone is told again: Teams ignores the first told after a join. */
const REPEATS = 2;

export type CallDeps = {
  post: (url: string, chain: string, body: Doc, signal?: AbortSignal) => Promise<Doc>;
  /** A long poll (the conversation's broker). */
  poll: (url: string, chain: string, signal?: AbortSignal) => Promise<Doc>;
  put: (url: string, chain: string, body: Doc, signal?: AbortSignal) => Promise<void>;
  /** The media relays' credentials (`trap/tokens`). */
  relays?: (signal?: AbortSignal) => Promise<Doc>;
  sleep?: (ms: number) => Promise<void>;
  pushes: (listener: (envelope: Doc) => void) => () => void;
  /** Tells each conversation Teams says is over, by its controller. */
  over?: (listener: (conversation: string) => void) => () => void;
  id: () => string;
  me: { mri: string; name: string };
  surl: string;
  route?: () => string | null;
  /** Tells each loss and return of the socket. */
  up?: (listener: (up: boolean) => void) => () => void;
  /** Has the sockets prove they still work, the media just cut. */
  prove?: () => void;
  record?: CallRecord;
};
type Step = Parameters<CallRecord['step']>[0];

class DescriptionRetry {
  again = 0;
  until = Infinity;
  conflicts = 0;
  stopped = false;

  refused(status: number, started: number, now: number): void {
    if (status === 406) this.until = Math.min(this.until, started + DESCRIPTION_WINDOW_MS);
    else if (status === 491) this.conflicts += 1;
    else this.stopped = true;
    this.stopped ||= this.conflicts >= DESCRIPTION_CONFLICTS || now >= this.until;
    this.again = now + CHECK_MS;
  }
}

const newCaller = (deps: CallDeps, participant: string | null = null): Caller =>
  ({ ...deps.me, endpoint: deps.id(), participant: participant ?? deps.id(), surl: deps.surl, random: deps.id() });
const statusOf = (error: unknown) => (typeof (error as { status?: unknown } | null)?.status === 'number' ? (error as { status: number }).status : 0);
const sendingOf = (engine: ExternalCallEngine): Sending => engine.sending?.() ?? NOT_SENDING;

/** How long the relays' credentials may take before a call goes without them. */
const RELAYS_MS = 5000;

/** Teams' media relays, for a network that lets the media out no other way; none when they cannot be had. */
async function relaysOf(deps: CallDeps): Promise<IceServer[]> {
  if (deps.relays === undefined) return [];
  const request = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<null>((resolve) => { timer = setTimeout(() => resolve(null), RELAYS_MS); });
  try {
    const tokens = await Promise.race([deps.relays(request.signal), late]);
    if (tokens === null) {
      deps.record?.step('relays', 'none in time');
      return [];
    }
    const servers = relayServers(tokens);
    deps.record?.step('relays', ['obtained', servers.length]);
    return servers;
  } catch (error) {
    deps.record?.step('relays', outcome(error));
    return [];
  } finally {
    clearTimeout(timer);
    request.abort();
  }
}

/** `made`, once the record has its outcome. */
async function noted<T>(deps: CallDeps, step: Step, made: Promise<T>): Promise<T> {
  try {
    const answer = await made;
    deps.record?.step(step, outcome());
    return answer;
  } catch (error) {
    deps.record?.step(step, outcome(error));
    throw error;
  }
}

/** Whether this side left the voice session just opened, while Teams has yet to take the call. */
class Presence {
  private gone = false;
  readonly left: ReturnType<ExternalCallEngine['left']>;

  constructor(engine: ExternalCallEngine) {
    this.left = engine.left();
    void this.left.then(() => { this.gone = true; });
  }

  check(): void {
    if (this.gone) throw new Error(CALL_LEFT);
  }

  /** What `work` gives, or the refusal as soon as this side leaves. */
  async during<T>(work: Promise<T>): Promise<T> {
    const done = await Promise.race([work, this.left.then((): never => { throw new Error(CALL_LEFT); })]);
    this.check();
    return done;
  }
}

/** Leaves the conversation `created` describes, taken as this side left. */
async function leaveCreated(deps: CallDeps, chain: string, caller: Caller, created: Doc | null): Promise<void> {
  const leave = (created?.links as Doc | undefined)?.leave;
  if (typeof leave === 'string') await deps.post(leave, chain, leaveBody(caller)).catch(() => {});
}

/** The engine's first offer as Teams takes it. */
function firstOffer(deps: CallDeps, gathered: string, sending: Sending, layout: Layout): string {
  const sent = teamsOffer(gathered, sending, layout);
  deps.record?.step('candidates gathered', ...candidates(gathered));
  deps.record?.step('candidates sent', ...candidates(sent));
  return sent;
}

type Pushes = { stop: () => void; attach: (handle: (envelope: Doc) => void) => void };

/** The call's pushes, held from before its first request until the run takes them. */
function listen(deps: CallDeps): Pushes {
  const queued: Doc[] = [];
  let handle: (envelope: Doc) => void = (envelope) => { queued.push(envelope); };
  const stop = deps.pushes((envelope) => handle(envelope));
  return {
    stop,
    attach: (next) => {
      handle = next;
      for (const envelope of queued.splice(0)) next(envelope);
    },
  };
}

/** Places a call on `engine`; resolves once Teams took it, the call then running until it ends or is left. */
export async function placeExternalCall(deps: CallDeps, engine: ExternalCallEngine, to: readonly string[], thread: string | null): Promise<void> {
  const caller: Caller = newCaller(deps);
  const chain = deps.id();
  await engine.start(caller.endpoint, { iceServers: await relaysOf(deps) });
  const presence = new Presence(engine);
  const layout = new Layout();
  const offer = firstOffer(deps, await presence.during(engine.offer()), sendingOf(engine), layout);
  const pushes = listen(deps);
  let created: Doc | null = null;
  try {
    created = await noted(deps, 'call request', deps.post(EPCONV, chain, placeCallBody(caller, to, thread, offer, deps.id())));
    presence.check();
  } catch (error) {
    pushes.stop();
    await leaveCreated(deps, chain, caller, created);
    throw error;
  }
  new RunningCall(deps, engine, { caller, chain, created, layout, invited: to.length, other: to.length === 1 ? to[0]! : null, left: presence.left }, pushes).start();
}

/**
 * Joins or starts a call of a thread's own on `engine`, carried as Teams' web
 * client carries one through its media server (a data channel, a section per
 * video shown): `join` (the running call, else the meeting), `{ ring }` placing a
 * group chat's call ringing its people, or with none starting the channel's
 * call. Resolves once Teams took it.
 */
export async function joinThreadCall(deps: CallDeps, engine: ExternalCallEngine, thread: string, join: MeetingJoin | { ring: readonly string[] } | null): Promise<void> {
  const caller: Caller = newCaller(deps);
  const chain = deps.id();
  deps.record?.step('group call', join === null ? 'starts a channel call' : 'ring' in join ? 'rings a group' : 'joins the running call or meeting');
  await engine.start(caller.endpoint, { dataChannel: DATA_LABEL, receiveVideos: GROUP_RECEIVERS, videoUpFront: true, iceServers: await relaysOf(deps) });
  const presence = new Presence(engine);
  const layout = Layout.group();
  const offer = firstOffer(deps, await presence.during(engine.offer()), sendingOf(engine), layout);
  const described = (body: Doc) => describeMedia(body, mediaDescriptions(layout, NOT_SENDING));
  const pushes = listen(deps);
  let created: Doc | null = null;
  const request = async (): Promise<Doc> => {
    if (join === null) return deps.post(EPCONV, chain, described(startChannelCallBody(caller, thread, offer)));
    if ('ring' in join) return deps.post(EPCONV, chain, described(placeCallBody(caller, join.ring, thread, offer, deps.id())));
    created = await deps.post(EPCONV, chain, joinMeetingBody(caller, join));
    presence.check();
    const controller = created.conversationController;
    if (typeof controller !== 'string') throw new Error('call_join_failed');
    return deps.post(controller, chain, described(joinMeetingCallBody(caller, join, offer)));
  };
  try {
    created = await noted(deps, 'call request', request());
    presence.check();
  } catch (error) {
    pushes.stop();
    if (leftHere(error)) await leaveCreated(deps, chain, caller, created);
    throw error;
  }
  if (join !== null && 'ring' in join && join.ring.length > 0) engine.progress?.('ringing');
  new RunningCall(deps, engine, { caller, chain, created, layout, invited: join !== null && 'ring' in join ? join.ring.length : 0, left: presence.left }, pushes).start();
}

/** How far taking a call went when it failed: `attach`, not in the call; `offer`, out of it again; `media`, the engine's connection given over to it. */
export class CallRefused extends Error {
  readonly step: 'attach' | 'offer' | 'media';
  readonly status: number;

  constructor(step: CallRefused['step'], status: number, message: string) {
    super(message);
    this.step = step;
    this.status = status;
  }
}

/** Answers a ringing call on `engine`, `other` calling; then the call runs as a placed one. */
export async function answerExternalCall(deps: CallDeps, engine: ExternalCallEngine, ring: TeamsAnswering, other: string | null = null): Promise<void> {
  const call = await takeCall(deps, engine, ring, true);
  call.other = other;
  call.start();
}

/** Takes the call `ring` invites to: attaches a new endpoint to it, answers its offer and accepts it. With `opening` on a new voice session, else on the running one's, whose connection this call takes over. */
async function takeCall(deps: CallDeps, engine: ExternalCallEngine, ring: TeamsAnswering, opening: boolean, signal?: AbortSignal): Promise<RunningCall> {
  const { answerOffer } = engine;
  if (answerOffer === undefined) throw new Error('call_not_answerable');
  const caller = newCaller(deps, ring.participant);
  const chain = deps.id();
  const pushes = listen(deps);
  let step: CallRefused['step'] = 'attach';
  let created: Doc | null = null;
  let presence: Presence | null = null;
  const progress = new AbortController();
  try {
    const answer = await noted(deps, 'attach', deps.post(ring.attach, chain, attachBody(caller, ring.conversation, ring.offer !== null), signal));
    created = attached(answer);
    const links = created?.links as Doc | undefined;
    if (created === null || typeof links?.acceptance !== 'string') throw new Error('call_attach_failed');
    step = 'offer';
    const offer: TeamsOffer | null = ring.offer ?? offerIn((answer.callInvitation as Doc | undefined)?.mediaContent);
    if (offer === null) throw new Error('call_offer_missing');
    caller.sdpType = offer.sdpType ?? caller.sdpType;
    const group = fromMediaServer(offer.sdp);
    const layout = group ? Layout.group() : new Layout();
    const plain = plainOffer(offer.sdp, layout);
    if (plain === null) throw new Error('call_offer_invalid');
    if (opening) {
      if (!group && typeof links.progress === 'string') void deps.post(links.progress, chain, ringingBody(caller), progress.signal).catch(() => {});
      await engine.start(caller.endpoint, { iceServers: await relaysOf(deps) });
      presence = new Presence(engine);
    }
    step = 'media';
    if (signal?.aborted) throw new Error(CALL_LEFT);
    const answering = group || !opening ? answerOffer(plain, { fresh: true, dataChannel: group ? DATA_LABEL : null }) : answerOffer(plain);
    const local = await (presence?.during(answering) ?? answering);
    if (local === null) throw new Error('call_answer_failed');
    const sending = sendingOf(engine);
    const sent = teamsAnswer(local, offer.sdp, sending, layout);
    deps.record?.step('candidates gathered', ...candidates(local));
    deps.record?.step('candidates sent', ...candidates(sent));
    const accepted = await noted(deps, 'acceptance', deps.post(links.acceptance, chain, acceptBody(caller, sent, offer.mediaLeg, modalities(layout, sending)), signal));
    presence?.check();
    const leg = takeLinks(legLinksOf(created), legLinksOf(accepted));
    return new RunningCall(deps, engine, { caller, chain, created, layout, answered: true, leg, mediaLeg: offer.mediaLeg, left: presence?.left }, pushes);
  } catch (error) {
    pushes.stop();
    await leaveCreated(deps, chain, caller, created);
    throw new CallRefused(step, statusOf(error), error instanceof Error ? error.message : 'call_answer_failed');
  } finally {
    progress.abort();
  }
}

/** The call this one was transferred from, kept until this one is taken. */
type Handover = { completion: string | null; leave: string | null; caller: Caller; chain: string };

/** Calls whom a transfer names in place of the running call, which is left once they take the new one. */
async function followTransfer(deps: CallDeps, engine: ExternalCallEngine, transfer: Transfer, from: Omit<Handover, 'completion'>, signal: AbortSignal): Promise<RunningCall> {
  if (engine.newOffer === undefined) throw new CallRefused('attach', 0, 'call_not_transferable');
  if (transfer.acceptance !== null) await noted(deps, "transfer's acceptance", deps.post(transfer.acceptance, from.chain, TRANSFER_ACCEPTED, signal));
  const caller: Caller = { ...newCaller(deps), surl: from.caller.surl };
  const chain = deps.id();
  const pushes = listen(deps);
  try {
    if (signal.aborted) throw new Error(CALL_LEFT);
    const plain = await engine.newOffer();
    if (plain === null) throw new Error('call_offer_missing');
    const layout = new Layout();
    const created = await noted(deps, 'transferred call request', deps.post(EPCONV, chain, placeTransferredBody(caller, transfer, teamsOffer(plain, sendingOf(engine), layout), deps.id()), signal));
    return new RunningCall(deps, engine, { caller, chain, created, layout, invited: 1, other: transfer.target, handover: { ...from, completion: transfer.completion } }, pushes);
  } catch (error) {
    pushes.stop();
    if (!signal.aborted && transfer.completion !== null) await deps.post(transfer.completion, from.chain, transferCompletedBody(TRANSFER_FAILED)).catch(() => {});
    throw new CallRefused('media', statusOf(error), 'call_transfer_failed');
  }
}

/** How often a call leg is told this side is still in the call: 0.9 of Teams' `callKeepAliveInterval`, at least once a minute. Mirrors `keep_alive_every` in `crates/rv-teams/src/calling.rs`. */
export function keepAliveMs(intervalSeconds: number | null): number {
  return intervalSeconds === null ? 60_000 : Math.min(60_000, Math.max(5_000, Math.floor(intervalSeconds * 900)));
}

/** A video source request as the call leg's `controlVideoStreaming` link takes it. */
export function controlVideoBody(request: Record<string, unknown>): Doc {
  return { controlVideoStreaming: request };
}

export function requestVideoBody(mid: string, request: Record<string, unknown>): Doc {
  return { applyChannelParameters: { multiChannelParameter: { mids: [mid], mediaParameter: JSON.stringify({ controlVideoStreaming: request }) } } };
}

export function keepAliveRetryMs(failures: number): number | null {
  return [2_000, 5_000, 15_000, 30_000][failures - 1] ?? null;
}

const shares = (streams: readonly Source[]) => streams.some((s) => s.screen && s.live);
const screenStreams = (layout: Layout) => remoteVideos(layout).filter(([, label]) => label === 'screen').map(([stream]) => stream);

/**
 * The other side's screen sections a 1:1 call no longer shows: a share stopped
 * without a new offer, as the roster told it (its screen live, then not). A
 * roster that never told the share live says nothing of it, and a share
 * restarted takes a new section, as Teams never reuses a mid. Mirrors `Retired`
 * in `apps/desktop/crates/rv-core/src/teams_call/running.rs`.
 */
export class RetiredScreens {
  private readonly streams = new Set<string>();

  roster(before: readonly Source[], after: readonly Source[], screens: readonly string[]): void {
    if (shares(before) && !shares(after)) for (const stream of screens) this.streams.add(stream);
    else if (!shares(before) && shares(after)) this.streams.clear();
  }

  hides(stream: string): boolean {
    return this.streams.has(stream);
  }
}

/** Whether the others were told this side's microphone is muted. */
export class Microphone {
  private told: boolean | null = null;
  /** The endpoint's metadata went out under the first one. */
  private sequence = 1;
  private repeats = 0;
  private serverMuted = false;
  /** Muted here because someone else did: speaking again asks the service first. */
  silenced = false;

  /** The sequence number to tell `muted` under, when it is to be told now. */
  tell(muted: boolean, repeat: boolean): number | null {
    if (this.told !== muted) {
      this.told = muted;
      this.repeats = REPEATS;
    } else if (repeat && this.repeats > 0) this.repeats -= 1;
    else return null;
    this.sequence += 1;
    return this.sequence;
  }

  /** A join, whose first state Teams ignores. */
  joined(): void { this.told = null; }

  /** Whether the roster just told someone muted this side. */
  silences(serverMuted: boolean): boolean {
    const silenced = serverMuted && !this.serverMuted;
    this.serverMuted = serverMuted;
    this.silenced ||= silenced;
    return silenced;
  }
}

type Video = { stream: string; member: string; screen: boolean };

/** Whose the other side's videos are in a call no media server carries: the person listed, bots and recorders aside, else the one the call is with. */
export function otherSide(listed: readonly string[], other: string | null): string {
  const people = listed.filter((mri) => !isBot(mri));
  if (people.length === 1) return people[0]!;
  if (people.length > 1) return people.find((mri) => mri.toLowerCase() === other?.toLowerCase()) ?? people[0]!;
  return other ?? listed[0] ?? SOMEONE;
}

/** An offer Teams did not take yet, since another negotiation runs. */
export class Retry {
  private since: number | null = null;
  private waits = 0;

  /** The offer made at `offered` was refused: how long until it goes out again, null once given up. */
  refused(offered: number, now: number): number | null {
    this.since ??= offered;
    const until = this.since + PATIENCE_MS;
    if (now >= until) {
      this.over();
      return null;
    }
    const wait = this.waits === 0 ? 200 + Math.random() * 1300 : AGAIN_MS[Math.min(this.waits, AGAIN_MS.length) - 1]!;
    this.waits += 1;
    return Math.min(wait, until - now);
  }

  /** The other negotiation ended. */
  wayFree(): void {
    this.waits = 0;
  }

  over(): void {
    this.since = null;
    this.waits = 0;
  }
}

/** A group call's media server, spoken to on the data channel: which video it sends on which section. */
type Group = {
  channel: Channel; routing: Routing; received: Received | null; watch: Watch | null; inbox: Inbox;
  /** What it takes of this side's own shared screen. */
  wished: Wished;
};

/** A call Teams took, as its run takes it over. */
type Taken = {
  caller: Caller; chain: string; created: Doc; layout: Layout;
  /** Whether the other side took the call already: one answered here. */
  answered?: boolean;
  leg?: LegLinks;
  mediaLeg?: string | null;
  /** How many people it rings. */
  invited?: number;
  /** The one person it is placed to or answered from. */
  other?: string | null;
  handover?: Handover | null;
  /** The engine's `left`, asked for as its session opened. */
  left?: ReturnType<ExternalCallEngine['left']>;
};

type Accepted = Extract<CallPushEvent, { kind: 'accepted' }>;
type Negotiation = Extract<CallPushEvent, { kind: 'negotiation' }>;

/**
 * A call's run until it ends: the broker lease, the endpoint metadata, the
 * answer (when placed here), this side's new offers and Teams' answers to them,
 * Teams' own offers, the roster, the videos and the end. One step at a time, in
 * the order they came.
 */
class RunningCall {
  private readonly caller: Caller;
  private readonly chain: string;
  private readonly created: Doc;
  private layout: Layout;
  private answered: boolean;
  private answeredAt: number | null;
  private leg: LegLinks;
  private mediaLeg: string | null;
  private readonly invited: number;
  other: string | null;
  private refused = 0;
  private handover: Handover | null;
  /** The answer a ringing client prepared before its person picked up. */
  private early: string | null = null;
  private done = false;
  private readonly steps: (() => Promise<void>)[] = [];
  private stepping = false;
  private unsubscribe: (() => void)[] = [];
  private ringing: ReturnType<typeof setTimeout> | undefined;
  private check: ReturnType<typeof setInterval> | undefined;
  private heartbeat: ReturnType<typeof setInterval> | undefined;
  private asking: ReturnType<typeof setTimeout> | undefined;
  private completing: ReturnType<typeof setTimeout> | undefined;
  private keeping: ReturnType<typeof setTimeout> | undefined;
  /** The address this call is reached at, still to be told to its leg and to its conversation. */
  private telling = { leg: NOTHING_TO_TELL, conversation: NOTHING_TO_TELL };
  private tellingAgain: ReturnType<typeof setTimeout> | undefined;
  private keepEvery = keepAliveMs(null);
  private keepFailures = 0;
  private checkNumber = 0;
  private readonly roster = new Map<string, { name: string; muted: boolean; held: boolean }>();
  private held: 'offer' | 'service' | null = null;
  private readonly hold?: HoldSession;
  private readonly holdBots = new Set<string>();
  private readonly direct: boolean;
  private readonly order = new RosterOrder();
  private readonly sources = new Map<string, Source[]>();
  private readonly retired = new RetiredScreens();
  /** Whether the roster showed this endpoint; one it no longer names is gone only once its leg says so too. */
  private listed = false;
  private group: Group | null = null;
  private shown: Video[] = [];
  private members = '[]';
  private sentNow = NOT_SENDING;
  private readonly told = { sent: NOT_SENDING, wanted: NOT_SENDING, retry: new DescriptionRetry(), request: 1, cameraDescribed: false, shares: 0 };
  private readonly microphone = new Microphone();
  private waiting: [string, Renewal] | null = null;
  /** Whether another call is being placed on the engine: its offer is not this one's. */
  private handing = false;
  /** The videos of this side Teams was last offered. */
  private agreed = NOT_SENDING;
  /** This side's share as Teams knows it, to tell who gives way when someone else shares. */
  private readonly ownShare: { listed: boolean; stream: number | null; accepted: number | null } = { listed: false, stream: null, accepted: null };
  private shareEnded = false;
  private announcing: ReturnType<typeof setTimeout> | null = null;
  private offered: { callback: string; at: number; renewal: Renewal; before: Sending } | null = null;
  private readonly retry = new Retry();
  private again: ReturnType<typeof setTimeout> | null = null;
  /** Whether what goes out again restarts the connection, whatever this side sends. */
  private restarts = false;
  private readonly acknowledged = new Set<string>();

  private readonly requests = new AbortController();
  private readonly deps: CallDeps;
  private voicemail = false;
  private readonly engine: ExternalCallEngine;
  private readonly left: Taken['left'];
  private readonly pushes: Pushes;

  constructor(deps: CallDeps, engine: ExternalCallEngine, taken: Taken, pushes: Pushes) {
    this.deps = deps;
    this.engine = engine;
    this.pushes = pushes;
    this.caller = taken.caller;
    this.chain = taken.chain;
    this.created = taken.created;
    this.layout = taken.layout;
    this.answered = taken.answered ?? false;
    this.answeredAt = this.answered ? Date.now() : null;
    this.leg = taken.leg ?? NO_LINKS;
    this.mediaLeg = taken.mediaLeg ?? null;
    this.invited = taken.invited ?? 0;
    this.other = taken.other ?? null;
    this.direct = !taken.layout.group && this.invited <= 1;
    this.handover = taken.handover ?? null;
    this.left = taken.left;
    if (engine.localHold) this.hold = new HoldSession(engine.localHold, {
      caller: this.caller,
      leg: () => this.leg,
      peer: () => this.answered && !this.voicemail && !this.handing && this.oneToOne()
        && this.other !== null && !isBot(this.other) && !this.other.toLowerCase().endsWith(ECHO_BOT)
        ? otherSide([...this.roster.keys()], this.other) : null,
      id: () => this.deps.id(),
      postTransfer: (url, body, signal) => this.deps.post(url, this.chain, body, signal),
      finishTransfer: reason => this.end(reason, true),
      sending: () => sendingOf(engine),
      send: async ({ url, body }) => {
        try {
          return { ok: await this.send(url, body) };
        } catch (error) {
          return { error: statusOf(error) };
        }
      },
      end: reason => this.end(reason, reason === 'connect_failed'),
      refreshPeer: () => {
        this.showPeerHold();
        if (this.held && !this.hold?.suppressPeer && sendingOf(engine).screen) void this.endShare({ why: 'held' });
      },
    });
  }

  start(replacedWhileHeld = false): void {
    const { engine } = this;
    engine.lastParticipant?.(false);
    engine.remoteHold?.(null);
    const subscribe = this.link('subscribe');
    if (subscribe !== null) void this.holdLease(subscribe);
    const metadata = this.link('updateEndpointMetadata');
    if (metadata !== null) void noted(this.deps, 'endpoint metadata', this.deps.put(metadata, this.chain, endpointMetadataBody(this.caller), this.requests.signal)).catch(() => {});
    if (!this.answered) this.ringing = setTimeout(() => { if (!this.answered) this.end('no_answer', true); }, RINGING_MS);
    this.check = setInterval(() => { if (!this.stepping) this.step(() => this.due()); }, CHECK_MS);
    if (this.layout.group) engine.shareAccepted?.(false);
    this.unsubscribe = [
      engine.offers?.((sdp, made) => {
        if (this.handing) return;
        const renewal: Renewal = made?.fresh ? 'fresh' : made?.restart ? 'restart' : 'change';
        if (!this.answered) this.waiting = [sdp, renewal];
        else this.step(() => this.offer(sdp, renewal));
      }) ?? (() => {}),
      engine.sent?.((now) => {
        if (now.screen !== this.sentNow.screen && (now.screen || !this.shareEnded)) this.record?.step('own share', now.screen ? 'asked' : 'stopped here');
        this.shareEnded = false;
        this.sentNow = this.hold?.sending(now) ?? now;
        const blocked = this.hold?.silent || (this.held !== null && !this.hold?.suppressPeer);
        this.step(() => now.screen && blocked ? this.endShare({ why: 'held' }) : this.tell());
      }) ?? (() => {}),
      engine.spoken?.(() => this.step(() => this.speak(false))) ?? (() => {}),
      engine.media?.((news) => {
        if (news.kind === 'state' && (news.state === 'disconnected' || news.state === 'failed')) this.deps.prove?.();
        if (news.kind === 'screen') this.watch(news);
      }) ?? (() => {}),
      engine.data?.((frame) => {
        for (const message of this.group?.inbox.take(frame) ?? []) {
          if (message.type === 'vdclc') this.step(() => this.wished(null, wishesOf(message)));
        }
      }) ?? (() => {}),
      this.deps.up?.((up) => this.step(async () => {
        if (up && !this.followRoute()) void this.checkLeg();
        await engine.signalling?.(up);
      })) ?? (() => {}),
      this.deps.over?.((over) => {
        const own = this.created.conversationController;
        if (this.answeredAt === null || Date.now() - this.answeredAt < SETTLED_MS) return;
        if (typeof own === 'string' && sameConversation(over, own)) this.end('remote_ended', false);
      }) ?? (() => {}),
    ];
    this.hold?.start(replacedWhileHeld);
    if (this.answered) {
      this.step(async () => {
        await this.register();
        await this.settled();
        await this.speak(false);
      });
    }
    this.pushes.attach((envelope) => {
      if (this.done || !isCallCallback(envelope, this.caller.endpoint)) return;
      if (typeof envelope.url === 'string' && /\/call\/transfer(Acceptance|Completion)\/?(?:\?|$)/.test(envelope.url)) {
        this.hold?.transfer?.push(envelope);
        return;
      }
      const event = callPushEvent(envelope);
      if (event.kind === 'ended') this.end(endReason(event.end, this.answered), false, event.end);
      else this.step(() => this.take(event, envelope));
    });
    void (this.left ?? engine.left()).then((reason) => {
      if (typeof reason === 'string' && reason !== 'client_initiated') this.record?.end('by the media engine', reason);
      else this.record?.end('by the user', 'left');
      this.leave(true);
    });
  }

  private step(task: () => Promise<void>): void {
    if (this.done) return;
    this.steps.push(task);
    if (this.stepping) return;
    this.stepping = true;
    void (async () => {
      while (this.steps.length > 0 && !this.done) await this.steps.shift()!().catch(() => {});
      this.steps.length = 0;
      this.stepping = false;
    })();
  }

  private link(name: string): string | null {
    const link = (this.created.links as Doc | undefined)?.[name];
    return typeof link === 'string' ? link : null;
  }

  private get record(): CallRecord | undefined {
    return this.deps.record;
  }

  private send(url: string, body: Doc): Promise<Doc> {
    if (this.done) return Promise.reject(new Error(CALL_LEFT));
    return this.deps.post(url, this.chain, body, this.requests.signal);
  }

  /** Posts on the call; false when refused, for a step the call goes on without. */
  private async post(step: Step, link: string, body: Doc): Promise<boolean> {
    return (await this.refusal(step, link, body)) === null;
  }

  /** The status a post was refused with, 0 when it got no answer; null once taken. */
  private async refusal(step: Step, link: string, body: Doc): Promise<number | null> {
    try {
      await noted(this.deps, step, this.send(link, body));
      return null;
    } catch (error) {
      return statusOf(error);
    }
  }

  private async holdLease(first: string): Promise<void> {
    const sleep = this.deps.sleep ?? ((ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)));
    let url = first;
    let delay = 1000;
    while (!this.done) {
      try {
        url = nextSubscription(await this.deps.poll(url, this.chain, this.requests.signal)) ?? url;
        delay = 1000;
        this.record?.held('lease', outcome());
      } catch (error) {
        this.record?.held('lease', outcome(error));
        if ([404, 410].includes(statusOf(error))) url = first;
        if (this.done) return;
        await sleep(delay);
        delay = Math.min(delay * 2, 5000);
      }
    }
  }

  /** Stops following the call, leaving the engine to whatever goes on. */
  private stop(): boolean {
    if (this.done) return false;
    this.done = true;
    this.hold?.stop();
    this.requests.abort();
    this.steps.length = 0;
    clearTimeout(this.ringing);
    clearTimeout(this.keeping);
    clearTimeout(this.tellingAgain);
    clearInterval(this.check);
    this.announced();
    this.waitNoMore();
    clearInterval(this.heartbeat);
    clearTimeout(this.asking);
    clearTimeout(this.completing);
    this.pushes.stop();
    for (const unsubscribe of this.unsubscribe) unsubscribe();
    return true;
  }

  /** Ends the call here: the window told `reason`, and with `leave` Teams, which did not end it, told too. */
  private end(reason: string, leave: boolean, codes?: { code: number; subCode: number }): void {
    if (this.done) return;
    if (!leave && (codes || reason === 'remote_ended')) {
      const outcome = this.hold?.transfer?.peerEnded();
      if (outcome) {
        reason = outcome;
        leave = true;
      }
    }
    const by: By = leave ? 'by the app' : 'by Teams';
    this.record?.end(by, reason, codes);
    void this.engine.ended(reason);
    this.leave(leave);
  }

  /** Stops following the call, with `leave` telling Teams so. */
  private leave(leave: boolean): void {
    if (!this.stop()) return;
    const link = this.link('leave');
    if (leave && link !== null) void noted(this.deps, 'leave', this.deps.post(link, this.chain, leaveBody(this.caller))).catch(() => {});
    void this.handOver(TRANSFER_UNANSWERED);
  }

  private async endShare(why: ShareEnd): Promise<void> {
    this.shareEnded = true;
    this.record?.step('own share', why.why === 'refused' ? 'refused by Teams' : why.why === 'held' ? 'stopped by a hold' : "stopped by someone else's");
    await this.engine.shareEnded?.(why);
  }

  private shareAccepted(): void {
    this.record?.step('own share', 'accepted by Teams');
    this.ownShare.accepted = Date.now();
    this.engine.shareAccepted?.(true);
  }

  private announced(): void {
    if (this.announcing !== null) clearTimeout(this.announcing);
    this.announcing = null;
  }

  /** No address came to announce the share at: it ends, unless one just did. */
  private async giveUpAnnouncing(): Promise<void> {
    this.announcing = null;
    if (this.leg.mediaDescriptions !== null) return this.tell();
    if (!this.sentNow.screen) return;
    this.record?.step('own share', 'no address to announce it');
    await this.endShare({ why: 'refused' });
  }

  private oneToOne(): boolean {
    return (this.direct || this.other !== null) && [...this.roster.keys()].filter((id) => !isBot(id)).length <= 1;
  }

  private async remoteHold(held: 'offer' | 'service' | null): Promise<void> {
    if (held !== null && (!this.answered || !this.oneToOne())) return;
    this.held = held;
    this.showPeerHold();
    if (held !== null && !this.hold?.suppressPeer && sendingOf(this.engine).screen) await this.endShare({ why: 'held' });
  }

  private showPeerHold(): void {
    const person = [...this.roster].find(([id]) => !isBot(id));
    this.engine.remoteHold?.(this.held === null || this.hold?.suppressPeer ? null : person?.[1].name ?? '');
  }

  /** Ends this side's share when the `offer` holds the call or, in a call with one person, brings their screen; a group call's roster tells the latter. */
  private async yieldShare(offer: string, next: Layout): Promise<void> {
    if (onHold(offer)) return this.remoteHold('offer');
    if (this.held === 'offer' && !next.group) await this.remoteHold(null);
    if (!sendingOf(this.engine).screen) return;
    const shown = (layout: Layout) => screenStreams(layout).some((stream) => !this.retired.hides(stream));
    if (next.group || !shown(next) || shown(this.layout)) return;
    const name = this.roster.get(otherSide([...this.roster.keys()], this.other))?.name;
    await this.endShare({ why: 'taken', name: name || null });
  }

  /** What time alone makes due: the socket's route moved, an offer unanswered, or something told again. */
  private followRoute(): boolean {
    const route = this.deps.route?.() ?? null;
    if (route === null || route === this.caller.surl) return false;
    this.caller.surl = route;
    this.record?.step('address', 'changed');
    const now = Date.now();
    this.telling = { leg: { at: now, failures: 0 }, conversation: { at: now, failures: 0 } };
    this.tellRoute();
    return true;
  }

  private async due(): Promise<void> {
    this.followRoute();
    if (this.offered !== null && Date.now() - this.offered.at > ANSWER_MS) {
      this.record?.step('new offer', 'never answered');
      await this.withdraw(true);
    }
    await this.tell();
    await this.speak(true);
  }

  /** Tells the call's address to those who have not taken it yet. */
  private tellRoute(): void {
    const due = ({ at }: Telling) => at !== null && at <= Date.now();
    const leg = due(this.telling.leg), conversation = due(this.telling.conversation);
    if (this.deps.route && this.deps.route() !== this.caller.surl) {
      // Nothing is told while the address itself is gone.
      const later = ({ at, failures }: Telling): Telling => ({ at: at === null ? null : Math.max(at, Date.now() + CHECK_MS), failures });
      this.telling.leg = later(this.telling.leg);
      this.telling.conversation = later(this.telling.conversation);
      return this.tellLater();
    }
    const { callLeg } = this.leg, links = this.link('notificationLinks');
    const telling = this.telling;
    if (leg && callLeg !== null) {
      telling.leg = { ...telling.leg, at: null };
      void this.refusal('call leg', callLeg, registerOnLegBody(this.caller)).then((status) => {
        if (this.done || this.telling !== telling || this.leg.callLeg !== callLeg) return;
        this.registered(status);
      });
    } else if (leg) telling.leg = NOTHING_TO_TELL;
    if (conversation && links !== null) {
      telling.conversation = { ...telling.conversation, at: null };
      void this.refusal('notification links', links, notificationLinksBody(this.caller)).then((status) => {
        if (this.done || this.telling !== telling) return;
        telling.conversation = this.afterTelling(telling.conversation, status);
        this.tellLater();
      });
    } else if (conversation) telling.conversation = NOTHING_TO_TELL;
    this.tellLater();
  }

  /** Told, or with nobody to tell; again later when it was refused. */
  private afterTelling({ failures }: Telling, refused: number | null): Telling {
    if (refused === null || refused === 404 || refused === 410) return NOTHING_TO_TELL;
    return { at: Date.now() + TELL_AGAIN_MS[Math.min(failures, TELL_AGAIN_MS.length - 1)]!, failures: failures + 1 };
  }

  private tellLater(): void {
    clearTimeout(this.tellingAgain);
    const next = Math.min(this.telling.leg.at ?? Infinity, this.telling.conversation.at ?? Infinity);
    if (this.done || next === Infinity) return;
    this.tellingAgain = setTimeout(() => this.tellRoute(), Math.max(0, next - Date.now()));
  }

  private async renewNotifications(): Promise<void> {
    const link = this.link('notificationLinks');
    if (link === null) return;
    const told = await this.send(link, notificationLinksBody(this.caller)).then(() => outcome(), outcome);
    this.record?.held('notification links', told);
  }

  private keepAlive(every: number): void {
    if (this.done) return;
    clearTimeout(this.keeping);
    this.keeping = setTimeout(() => this.checkLeg(), every);
  }

  private async checkLeg(): Promise<void> {
    const leg = this.leg.callLeg;
    if (this.done || leg === null) return;
    clearTimeout(this.keeping);
    const check = ++this.checkNumber;
    const failure = await this.send(leg, KEEP_ALIVE_BODY).then(
      () => null, (error: unknown) => ({ status: statusOf(error), result: outcome(error) }),
    );
    if (this.done || check !== this.checkNumber) return;
    this.record?.held('keep-alive', failure?.result ?? outcome());
    if (failure?.status === 404 || failure?.status === 410) return this.end('remote_ended', false);
    const again = failure === null ? null : keepAliveRetryMs(++this.keepFailures);
    if (again === null) this.keepFailures = 0;
    this.keepAlive(again === null ? this.keepEvery : Math.min(again, this.keepEvery));
    void this.renewNotifications();
  }

  private registered(status: number | null): void {
    if (status === 404 || status === 410) return this.end('remote_ended', false);
    this.telling.leg = this.afterTelling(this.telling.leg, status);
    this.tellLater();
  }

  private async register(replacing = false): Promise<void> {
    const leg = this.leg.callLeg;
    if (leg === null) return;
    this.checkNumber++;
    this.keepFailures = 0;
    const telling = this.telling;
    telling.leg = NOTHING_TO_TELL;
    this.keepAlive(this.keepEvery);
    const status = await this.refusal('call leg', leg, registerOnLegBody(this.caller));
    if (this.done || this.telling !== telling || this.leg.callLeg !== leg) return;
    if (replacing) return this.registered(status);
    telling.leg = this.afterTelling(telling.leg, status);
    this.tellLater();
  }

  private async takeLinks(newer: LegLinks): Promise<void> {
    if (this.done) return;
    const before = this.leg.callLeg;
    this.leg = takeLinks(this.leg, newer);
    this.hold?.show();
    if (this.leg.callLeg === before) return;
    if (before === null) await this.register();
    else void this.register(true);
  }

  /** The media negotiated anew: the media server greeted or asked again, what this side sends told, the others' videos shown. */
  private async settled(): Promise<void> {
    if (this.done) return;
    if (this.group === null && this.layout.group) await this.greet();
    else await this.route();
    await this.tell();
    await this.showVideos();
  }

  private async greet(): Promise<void> {
    const { engine } = this;
    const address = dataStream(this.layout);
    if (address === null || engine.sendData === undefined) return;
    const group: Group = { channel: new Channel(address), routing: new Routing(), received: null, watch: null, inbox: new Inbox(), wished: new Wished() };
    await engine.sendData(group.channel.syn());
    this.group = group;
    await this.route();
    if (this.done) return;
    clearInterval(this.heartbeat);
    this.heartbeat = setInterval(() => { if (this.group === group) void engine.sendData?.(group.channel.heartbeat()).catch(() => {}); }, 1000);
  }

  private async route(): Promise<void> {
    const { group } = this;
    if (group === null) return;
    const requests = group.routing.plan(videoSlots(this.layout), this.sources);
    const after = group.watch !== null;
    for (const [, source, screen] of requests) {
      if (screen) group.watch = source === null ? null : new Watch(group.received ?? { pictures: 0, packets: 0 }, after, Date.now());
    }
    await this.request(group, requests);
    this.askAgainLater();
  }

  /** Asks the media server for these videos on the data channel and, where Teams gives a link for it, there too: each way without waiting for the other. */
  private async request(group: Group, requests: readonly Request[]): Promise<void> {
    const slots = videoSlots(this.layout);
    const { channelParameters, videoControl } = this.leg;
    const posts: [string, Doc][] = [];
    for (const [stream, source, screen] of requests) {
      const request = group.channel.request(stream, source, screen);
      const mid = slots.find((slot) => slot.streamId === stream)?.mid ?? null;
      if (channelParameters !== null && mid !== null) posts.push([channelParameters, requestVideoBody(mid, request)]);
      else if (videoControl !== null) posts.push([videoControl, controlVideoBody(request)]);
      await this.engine.sendData?.(group.channel.sr(request));
    }
    void (async () => {
      for (const [link, body] of posts) {
        await this.send(link, body).then(() => this.record?.held('video request', outcome()), (error) => this.record?.held('video request', outcome(error)));
      }
    })();
  }

  private watch(received: Received): void {
    const { group } = this;
    if (group === null) return;
    group.received = { pictures: received.pictures, packets: received.packets };
    group.watch?.received(group.received, Date.now());
    this.askAgainLater();
  }

  /** The others' shared screen is asked for again while it gives no picture, if the engine tells. */
  private askAgainLater(): void {
    clearTimeout(this.asking);
    const at = this.group?.watch?.at ?? null;
    if (at === null || this.done) return;
    this.asking = setTimeout(() => this.step(async () => {
      const { group } = this;
      if (group === null || group.received === null || group.watch?.due(Date.now()) !== true) return;
      this.record?.held('their share', 'asked for again');
      await this.request(group, group.routing.asked(videoSlots(this.layout)));
      this.askAgainLater();
    }), Math.max(0, at - Date.now()));
  }

  /** What the media server takes of this side's videos, its shared screen's followed. */
  private async wished(sequence: number | null, wishes: readonly [number, ScreenWish][]): Promise<void> {
    const own = [ownStream(this.layout, 'screen'), this.ownShare.stream];
    const wish = wishes.find(([stream]) => own.includes(stream))?.[1];
    if (this.group === null || wish === undefined || !sendingOf(this.engine).screen) return;
    await this.want(this.group.wished.hear(sequence, wish, Date.now()));
  }

  private async want(wish: ScreenWish | null): Promise<void> {
    clearTimeout(this.completing);
    const at = this.group?.wished.at ?? null;
    if (at !== null && !this.done) this.completing = setTimeout(() => this.step(async () => this.want(this.group?.wished.due(Date.now()) ?? null)), Math.max(0, at - Date.now()));
    if (wish === null) return;
    const taken = ([['blocks', wish.blocks], ['rate', wish.rate], ['kbps', wish.bits]] as const).flatMap(([name, value]) => value === null ? [] : [[name, value] as const]);
    this.record?.held('own share', 'Teams takes', ...taken);
    await this.engine.screenWanted?.(wish);
  }

  private async descriptionFailed(): Promise<void> {
    this.told.retry.stopped = true;
    if (this.told.wanted.screen && !this.told.sent.screen) await this.endShare({ why: 'refused' });
  }

  /** Tells Teams each change of what this side sends in a group call, as its web client does: the camera's capabilities before it first goes out, the sharer before a share, then every section's direction. */
  private async tell(): Promise<void> {
    if (this.done) return;
    const { told } = this;
    const now = this.hold?.sending(this.sentNow) ?? this.sentNow;
    if (now.camera !== told.wanted.camera || now.screen !== told.wanted.screen) Object.assign(told, { wanted: now, retry: new DescriptionRetry() });
    if (!now.screen) {
      this.ownShare.accepted = null;
      this.announced();
      this.group?.wished.over();
    }
    if (!this.answered || !this.layout.group || told.retry.stopped) return;
    if (Date.now() >= told.retry.until) return this.descriptionFailed();
    if (told.retry.again > Date.now()) return;
    const descriptions = this.leg.mediaDescriptions;
    if (descriptions === null) {
      if (now.screen && !told.sent.screen) this.announcing ??= setTimeout(() => this.step(() => this.giveUpAnnouncing()), ANNOUNCING_MS);
      return;
    }
    this.announced();
    for (const [step, label] of sendingSteps(told.sent, now)) {
      const starting = label === 'screen' && step.screen;
      if (label === 'camera' && step.camera && !told.cameraDescribed) {
        told.cameraDescribed = true;
        const mid = ownMid(this.layout, 'camera');
        if (this.leg.channelParameters !== null && mid !== null) await this.post("camera's capabilities", this.leg.channelParameters, cameraCapabilitiesBody(mid, 1));
      }
      const sharer = this.link('updateParticipantProperties');
      if (starting && sharer !== null) {
        told.shares += 1;
        await this.post('screen sharer', sharer, screenSharerBody(this.caller, told.shares, this.deps.id()));
      }
      told.request += 1;
      const started = Date.now();
      if (this.done) return;
      if (started >= told.retry.until) return this.descriptionFailed();
      try {
        const body = updateMediaDescriptionsBody(this.caller, mediaDescriptions(this.layout, step), label === 'screen', told.request);
        await noted(this.deps, 'media descriptions', this.send(descriptions, body));
      } catch (error) {
        if (this.done) return;
        told.retry.refused(statusOf(error), started, Date.now());
        if (told.retry.stopped) await this.descriptionFailed();
        return;
      }
      if (starting && !this.hold?.silent) this.shareAccepted();
      if (label === 'screen' && !step.screen) this.hold?.shareStopped();
      told.sent = step;
      told.retry = new DescriptionRetry();
    }
  }

  private async showVideos(): Promise<void> {
    const member = otherSide([...this.roster.keys()], this.other);
    const videos = this.group !== null ? this.group.routing.shown(videoSlots(this.layout))
      : remoteVideos(this.layout).filter(([stream, label]) => label !== 'screen' || !this.retired.hides(stream)).map(([stream, label]) => ({ stream, member, screen: label === 'screen' }));
    if (JSON.stringify(videos) === JSON.stringify(this.shown)) return;
    this.shown = videos;
    await this.showMembers();
    await this.engine.videos?.(videos);
  }

  /** Everyone listed, and whoever's video is shown without being so. */
  private async showMembers(): Promise<void> {
    const meeting = !this.oneToOne();
    const members = [...this.roster].filter(([id]) => meeting || !this.holdBots.has(id)).map(([id, { name, muted, held }]) => ({ id, name, muted, ...(meeting && held ? { held: true } : {}) }));
    const unlisted = this.group === null ? this.shown.find(({ member }) => !this.roster.has(member)) : undefined;
    if (unlisted !== undefined && !this.holdBots.has(unlisted.member)) members.push({ id: unlisted.member, name: '', muted: false });
    const now = JSON.stringify(members);
    if (now === this.members) return;
    this.members = now;
    await this.engine.roster(members);
  }

  /** Tells the others whether this side's microphone is muted. */
  private async speak(repeat: boolean): Promise<void> {
    if (this.done) return;
    if (!this.answered || this.engine.microphone === undefined) return;
    const muted = !this.engine.microphone();
    if (!muted && this.microphone.silenced) {
      this.microphone.silenced = false;
      const unmute = conversationLink(this.created, 'unmute');
      if (unmute !== null) await this.post('unmute', unmute, askUnmuteBody(this.caller));
    }
    const link = conversationLink(this.created, 'updateEndpointState');
    if (link === null) return;
    const sequence = this.microphone.tell(muted, repeat);
    if (sequence !== null) await this.post('microphone', link, microphoneStateBody(this.caller, muted, sequence, this.layout.group));
  }

  private sending(): Sending {
    const now = sendingOf(this.engine);
    return this.hold?.sending(now) ?? now;
  }

  /** This side's own new offer to Teams: its camera or screen started or stopped, or its connection is restarted. */
  private async offer(sdp: string, renewal: Renewal): Promise<void> {
    this.waitNoMore();
    const sending = this.sending();
    const link = this.leg.renegotiation ?? legLinksOf(this.created).renegotiation;
    if (link === null) {
      this.record?.step('new offer', 'no link');
      await this.engine.offerRejected?.();
      if (sending.screen && !this.agreed.screen) await this.endShare({ why: 'refused' });
      return;
    }
    if (renewal === 'fresh') this.renew(this.layout.group ? Layout.group() : new Layout());
    const offer = teamsOffer(sdp, sending, this.layout);
    const callback = this.deps.id();
    this.offered = { callback, at: Date.now(), renewal, before: this.agreed };
    const screen = this.agreed.screen !== sending.screen;
    this.agreed = sending;
    const body = renegotiateBody({ ...this.caller, random: callback }, offer, this.mediaLeg, modalities(this.layout, sending), screen, renewal);
    if (renewal === 'fresh' && this.layout.group) describeMedia(body, mediaDescriptions(this.layout, NOT_SENDING));
    this.record?.step('offers again', renewal === 'fresh' ? 'on a new connection' : renewal === 'restart' ? 'restarts the connection' : 'changes the videos');
    try {
      await noted(this.deps, 'new offer', this.send(link, body));
    } catch (error) {
      await this.withdraw(statusOf(error) === 491);
    }
  }

  private renew(layout: Layout): void {
    if (layout.group) this.engine.shareAccepted?.(false);
    else this.engine.lastParticipant?.(false);
    this.layout = layout;
    this.group = null;
    this.told.sent = NOT_SENDING;
    this.told.retry = new DescriptionRetry();
  }

  /** Takes this side's last offer back; with `again` it goes out anew, the other negotiation given the time to end. */
  private async withdraw(again: boolean): Promise<void> {
    if (this.done) return;
    this.layout.withdraw();
    const { offered, agreed: wanted } = this;
    if (offered === null) return;
    this.offered = null;
    this.agreed = offered.before;
    if (again && this.engine.offerAgain !== undefined) {
      const wait = this.retry.refused(offered.at, Date.now());
      if (wait !== null) {
        this.waitNoMore();
        this.restarts = offered.renewal !== 'change';
        this.again = setTimeout(() => this.step(() => this.offerAgain()), wait);
        return;
      }
    }
    this.retry.over();
    await this.engine.offerRejected?.();
    if (wanted.screen && !offered.before.screen) await this.endShare({ why: 'refused' });
  }

  private waitNoMore(): void {
    if (this.again !== null) clearTimeout(this.again);
    this.again = null;
  }

  /** A refused offer goes out once more, unless what it changed was taken back meanwhile. */
  private async offerAgain(): Promise<void> {
    if (this.again === null) return;
    this.again = null;
    const { camera, screen } = this.sending();
    if (this.restarts || camera !== this.agreed.camera || screen !== this.agreed.screen) return this.engine.offerAgain?.();
    this.retry.over();
    await this.engine.offerRejected?.();
  }

  private expectsReply(envelope: Doc): boolean {
    const { endpoint, random } = this.caller;
    const onLeg = isCallCallback(envelope, `${endpoint}/${random}`);
    if (!this.answered) return onLeg;
    return this.offered !== null && (onLeg || isCallCallback(envelope, `${endpoint}/${this.offered.callback}`));
  }

  private async take(event: CallPushEvent, envelope: Doc): Promise<void> {
    if ((event.kind === 'rejected' || (event.kind === 'accepted' && event.early)) && !this.expectsReply(envelope)) return;
    switch (event.kind) {
      case 'negotiation': return this.answer(event);
      case 'accepted': return this.accept(event);
      case 'relinked': return this.takeLinks(event.links);
      case 'wishes': return this.wished(event.sequence, event.wishes);
      case 'rejected':
        this.record?.step('new offer', event.crossed ? 'crossed another one' : 'refused by Teams');
        return this.withdraw(event.crossed);
      case 'roster': return this.takeRoster(event);
      case 'retargeted':
        if (event.playback) await this.remoteHold('service');
        return;
      case 'progress':
        if (!this.answered && !this.layout.group) {
          this.record?.step('progress', event.status);
          this.voicemail = event.status === 'voicemail';
          this.engine.progress?.(event.status);
        }
        return;
      case 'notComing':
        this.record?.step('someone called is not coming');
        this.refused += 1;
        if (!this.answered && this.invited > 0 && this.refused >= this.invited) this.end('no_answer', true);
        return;
      case 'replaced': return this.giveWay(takeCall({ ...this.deps, surl: this.caller.surl }, this.engine, event.answer, false, this.requests.signal), true);
      case 'transferred': {
        this.handing = true;
        const from = { leave: this.link('leave'), caller: this.caller, chain: this.chain };
        return this.giveWay(followTransfer(this.deps, this.engine, event.transfer, from, this.requests.signal), false);
      }
      default:
    }
  }

  /** Lets the call taking this one's place run; one that could not be taken leaves this one as it was, unless it has its media. */
  private async giveWay(taking: Promise<RunningCall>, leave: boolean): Promise<void> {
    let next: RunningCall;
    try {
      next = await taking;
    } catch (error) {
      this.handing = false;
      if (error instanceof CallRefused && error.step === 'media') this.end('connect_failed', true);
      return;
    }
    next.handover ??= this.handover;
    next.other ??= this.other;
    this.handover = null;
    if (this.done) next.leave(true);
    else {
      this.record?.step(leave ? 'goes on in the call replacing it' : 'goes on in the call it is transferred to');
      const silent = this.hold?.silent;
      this.leave(leave);
      next.start(silent);
    }
  }

  private async answer(event: Negotiation): Promise<void> {
    this.record?.step('Teams offers', event.fresh ? 'on a new connection' : 'on this connection');
    this.caller.sdpType = event.sdpType ?? this.caller.sdpType;
    this.layout.withdraw();
    this.waitNoMore();
    this.retry.wayFree();
    if (this.offered !== null) { this.agreed = this.offered.before; this.offered = null; }
    this.mediaLeg = event.mediaLeg ?? this.mediaLeg;
    await this.takeLinks(event.links);
    if (this.done) return;
    const local = await this.localAnswer(event.sdp, event.fresh);
    if (this.done) return;
    if (local === null) {
      this.record?.step("Teams' offer", 'cannot be answered');
      if (event.rejection !== null) await this.post('refusal', event.rejection, negotiationFailureBody(this.caller));
      return;
    }
    const sending = this.sending();
    const answer = teamsAnswer(local, event.sdp, sending, this.layout);
    await this.post("new offer's answer", event.answerLink, answerNegotiationBody(this.caller, answer, this.mediaLeg, modalities(this.layout, sending), event.fresh, event.escalation));
    await this.settled();
  }

  /** The engine's answer to Teams' new offer, a `fresh` one on a new connection; null when it cannot. */
  private async localAnswer(sdp: string, fresh: boolean): Promise<string | null> {
    const layout = !fresh ? this.layout.copy() : fromMediaServer(sdp) ? Layout.group() : new Layout();
    const plain = plainOffer(sdp, layout);
    if (plain === null || this.engine.answerOffer === undefined) return null;
    await this.yieldShare(sdp, layout);
    if (!fresh) {
      const local = await this.engine.answerOffer(plain);
      if (local !== null) this.layout = layout;
      return local;
    }
    const local = await this.engine.answerOffer(plain, { fresh: true, dataChannel: layout.group ? DATA_LABEL : null });
    if (local !== null) this.renew(layout);
    return local;
  }

  private async accept(event: Accepted): Promise<void> {
    this.caller.sdpType = event.sdpType ?? this.caller.sdpType;
    if (event.keepAliveSeconds !== null) {
      this.keepEvery = keepAliveMs(event.keepAliveSeconds);
      if (this.leg.callLeg !== null) this.keepAlive(this.keepEvery);
    }
    if (event.early && this.answered && this.layout.offering()) {
      await this.takeLinks(event.links);
      if (this.done) return;
      const answer = event.sdp === null ? null : plainAnswer(event.sdp, this.layout);
      if (answer === null) return;
      this.record?.step('new offer', 'answered');
      await this.engine.answer(answer);
      if (this.agreed.screen && this.offered?.before.screen === false && !this.hold?.silent) this.shareAccepted();
      if (!this.agreed.screen && this.offered?.before.screen) this.hold?.shareStopped();
      this.offered = null;
      this.retry.over();
      if (event.acknowledge !== null) await this.post("answer's acknowledgement", event.acknowledge, {});
      return this.settled();
    }
    // A media server's answer is the call's; a person's client answers before they pick up.
    if (event.early && !this.answered && !this.layout.group) {
      this.record?.step('answer before the pick-up');
      this.early = event.sdp;
      await this.takeLinks(event.links);
      if (event.acknowledge !== null) await this.post("early answer's acknowledgement", event.acknowledge, {});
      return;
    }
    const pickedUp = !this.answered;
    if (pickedUp) {
      this.record?.step('picked up');
      const sdp = event.sdp ?? this.early;
      const answer = sdp === null ? null : plainAnswer(sdp, this.layout);
      if (answer === null) return this.end('connect_failed', true);
      if (!this.voicemail) this.engine.progress?.(null);
      this.answered = true;
      this.answeredAt = Date.now();
      clearTimeout(this.ringing);
      await this.engine.answer(answer);
    }
    if (event.acknowledge !== null && !this.acknowledged.has(event.acknowledge)) {
      const answer = await noted(this.deps, 'acknowledgement', this.send(event.acknowledge, acknowledgeBody(this.caller))).catch(() => null);
      if (answer !== null) {
        this.acknowledged.add(event.acknowledge);
        this.leg = takeLinks(this.leg, { ...legLinksOf(answer), callLeg: null });
      }
    }
    await this.takeLinks(event.links);
    await this.settled();
    if (this.done) return;
    this.microphone.joined();
    await this.speak(false);
    if (!pickedUp) return;
    await this.handOver(0);
    const offer = this.waiting;
    this.waiting = null;
    if (offer !== null) await this.offer(...offer);
  }

  /** Tells who transferred the call how the new one went, and leaves theirs. */
  private async handOver(code: number): Promise<void> {
    const from = this.handover;
    if (from === null) return;
    this.handover = null;
    if (from.completion !== null) {
      const result = this.deps.post(from.completion, from.chain, transferCompletedBody(code), this.done ? undefined : this.requests.signal);
      const reported = noted(this.deps, "transfer's outcome", result).catch(() => {});
      if (!this.done) await reported;
    }
    if (from.leave !== null) await noted(this.deps, 'leaving the transferred call', this.deps.post(from.leave, from.chain, leaveBody(from.caller))).catch(() => {});
  }

  private async takeRoster(event: Extract<CallPushEvent, { kind: 'roster' }>): Promise<void> {
    const changes = this.order.take(event.changes, event.sequence);
    if (changes === null) return;
    const company = () => [...this.roster.keys()].some((id) => !isBot(id));
    const before = company();
    let audio: boolean | undefined;
    if (event.full) {
      const named = new Set(event.changes.map((c) => c.mri.toLowerCase()));
      for (const mri of [...this.roster.keys()]) if (!named.has(mri.toLowerCase())) { this.roster.delete(mri); this.sources.delete(mri); this.holdBots.delete(mri); }
    }
    const theirs = () => [...this.sources.values()].some(shares);
    const shared = theirs();
    const { listed, accepted } = this.ownShare;
    const precedes = listed || (accepted !== null && Date.now() - accepted > LISTING_MS);
    let taker: RosterChange | null = null;
    for (const change of changes) {
      if (change.detailsOnly) continue;
      if (change.mri.toLowerCase() === this.caller.mri.toLowerCase()) await this.toldOfSelf(change);
      else if (change.present) {
        this.retired.roster(this.sources.get(change.mri) ?? [], change.sources, screenStreams(this.layout));
        if (!shares(this.sources.get(change.mri) ?? []) && shares(change.sources)) taker = change;
        this.sources.set(change.mri, change.sources);
        const previous = this.roster.get(change.mri);
        if (!previous && this.hold?.suppressPeer && this.oneToOne() && isBot(change.mri)) this.holdBots.add(change.mri);
        const held = isBot(change.mri) ? undefined : change.audioHeld;
        if (held !== undefined) audio = held;
        this.roster.set(change.mri, { name: change.name || previous?.name || '', muted: change.muted, held: held ?? previous?.held ?? false });
      } else {
        this.sources.delete(change.mri);
        this.holdBots.delete(change.mri);
        this.roster.delete(change.mri);
      }
    }
    if (theirs() !== shared) this.record?.step('their share', shared ? 'over' : 'announced');
    if (this.done) return;
    const after = company();
    this.hold?.show();
    if (!this.oneToOne() || (before && !after)) {
      if (this.held !== null) await this.remoteHold(null);
    } else if (audio !== undefined) await this.remoteHold(audio ? 'service' : null);
    if (before !== after && this.answered && this.other !== null && this.layout.group) this.engine.lastParticipant?.(!after);
    if (taker !== null && sendingOf(this.engine).screen) {
      // Both told of at once: each side alone comes to the same one.
      const first = this.ownShare.listed && taker.mri.toLowerCase() < this.caller.mri.toLowerCase();
      if (precedes || first) await this.endShare({ why: 'taken', name: taker.name || null });
    }
    await this.route();
    await this.showMembers();
    await this.showVideos();
    await this.showMembers();
  }

  /** The roster's word on this account. It may name only what changed, so an endpoint it no longer names is gone only once its leg says so too. */
  private async toldOfSelf(change: RosterChange): Promise<void> {
    if (change.endpoints.some((id) => id.toLowerCase() === this.caller.endpoint.toLowerCase())) {
      this.listed = true;
      const listed = shares(change.sources);
      if (listed && !this.ownShare.listed) this.record?.step('own share', 'shown by the roster');
      this.ownShare.listed = listed;
      this.ownShare.stream = change.sources.find((source) => source.screen)?.id ?? this.ownShare.stream;
      if (this.microphone.silences(change.serverMuted) && this.engine.microphone?.()) await this.engine.setMicrophone?.(false);
      return;
    }
    if (!this.listed) return;
    this.listed = false;
    if (this.leg.callLeg === null) return;
    try {
      await this.send(this.leg.callLeg, KEEP_ALIVE_BODY);
    } catch (error) {
      if ([404, 406, 410].includes(statusOf(error))) this.end(change.present ? 'duplicate_identity' : 'remote_ended', false);
    }
  }
}
