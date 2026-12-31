/**
 * A Teams call as it runs: placed, joined or answered on the voice engine, then
 * its pushes, its media's negotiations, who is in it, and the call that takes
 * its place when it is merged or transferred. Mirrors `teams_call.rs` and
 * `teams_call/running.rs` in rv-core; brain/architecture/native-calls.
 */
import type { ExternalCallEngine, IceServer } from '@rocket-vibe/provider-api/calls';

import {
  acceptBody, acknowledgeBody, answerNegotiationBody, askUnmuteBody, attachBody, attached, callPushEvent, cameraCapabilitiesBody, conversationLink, dataStream, describeMedia,
  endpointMetadataBody, EPCONV, fromMediaServer, isCallCallback, joinMeetingBody, joinMeetingCallBody, KEEP_ALIVE_BODY, Layout, leaveBody, legLinksOf, mediaDescriptions, microphoneStateBody,
  modalities, negotiationFailureBody, nextSubscription, NO_LINKS, NOT_SENDING, notificationLinksBody, offerIn, ownMid, placeCallBody, placeTransferredBody, plainAnswer, plainOffer,
  registerOnLegBody, relayServers, ringingBody, remoteVideos, renegotiateBody, RosterOrder, sameConversation, screenSharerBody, sendingSteps, startChannelCallBody, takeLinks, teamsAnswer, teamsOffer, transferCompletedBody,
  TRANSFER_ACCEPTED, TRANSFER_FAILED, TRANSFER_UNANSWERED, updateMediaDescriptionsBody, videoSlots,
  type Caller, type CallPushEvent, type Doc, type LegLinks, type MeetingJoin, type Renewal, type RosterChange, type Sending, type TeamsAnswering, type TeamsOffer, type Transfer,
} from './calling.ts';
import { Channel, LABEL as DATA_LABEL, Routing, type Source } from './datachannel.ts';

/** How long a placed call rings before this side gives up, should Teams never say. */
const RINGING_MS = 90_000;
/** How long after its answer a call is told over by its own pushes alone: the push that follows an answer may name its conversation too. */
const SETTLED_MS = 5000;
/** The receive-only video sections a group call offers besides this side's camera and screen sections: four cameras and a shared screen in all. */
const GROUP_RECEIVERS = 3;
/** How often the socket's route, and what is due again, are looked at. */
const CHECK_MS = 2000;
/** How long Teams may take to answer an offer of this side's before it is taken back. */
const ANSWER_MS = 35_000;
/** How often an offer that crossed another negotiation, or that Teams never answered, goes out again. */
const OFFERS = 3;
/** How often what this side sends is told again while Teams moves the call. */
const TELLINGS = 5;
/** How often each state of the microphone is told again: Teams ignores the first told after a join. */
const REPEATS = 2;

export type CallDeps = {
  post: (url: string, chain: string, body: Doc) => Promise<Doc>;
  /** A long poll (the conversation's broker). */
  poll: (url: string, chain: string) => Promise<Doc>;
  put: (url: string, chain: string, body: Doc) => Promise<void>;
  /** The media relays' credentials (`trap/tokens`). */
  relays?: () => Promise<Doc>;
  sleep?: (ms: number) => Promise<void>;
  pushes: (listener: (envelope: Doc) => void) => () => void;
  /** Tells each conversation Teams says is over, by its controller. */
  over?: (listener: (conversation: string) => void) => () => void;
  id: () => string;
  me: { mri: string; name: string };
  surl: string;
  route?: () => string | null;
};

const newCaller = (deps: CallDeps, participant: string | null = null): Caller =>
  ({ ...deps.me, endpoint: deps.id(), participant: participant ?? deps.id(), surl: deps.surl, random: deps.id() });
const statusOf = (error: unknown) => (typeof (error as { status?: unknown } | null)?.status === 'number' ? (error as { status: number }).status : 0);
const sendingOf = (engine: ExternalCallEngine): Sending => engine.sending?.() ?? NOT_SENDING;

/** How long the relays' credentials may take before a call goes without them. */
const RELAYS_MS = 5000;

/** Teams' media relays, for a network that lets the media out no other way; none when they cannot be had. */
async function relaysOf(deps: CallDeps): Promise<IceServer[]> {
  if (deps.relays === undefined) return [];
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<null>((resolve) => { timer = setTimeout(() => resolve(null), RELAYS_MS); });
  try {
    const tokens = await Promise.race([deps.relays(), late]);
    return tokens === null ? [] : relayServers(tokens);
  } catch {
    return [];
  } finally {
    clearTimeout(timer);
  }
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
  const layout = new Layout();
  const offer = teamsOffer(await engine.offer(), sendingOf(engine), layout);
  const pushes = listen(deps);
  let created: Doc;
  try {
    created = await deps.post(EPCONV, chain, placeCallBody(caller, to, thread, offer, deps.id()));
  } catch (error) {
    pushes.stop();
    throw error;
  }
  new RunningCall(deps, engine, { caller, chain, created, layout, invited: to.length }, pushes).start();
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
  await engine.start(caller.endpoint, { dataChannel: DATA_LABEL, receiveVideos: GROUP_RECEIVERS, videoUpFront: true, iceServers: await relaysOf(deps) });
  const layout = Layout.group();
  const offer = teamsOffer(await engine.offer(), sendingOf(engine), layout);
  const described = (body: Doc) => describeMedia(body, mediaDescriptions(layout, NOT_SENDING));
  const pushes = listen(deps);
  let created: Doc;
  try {
    if (join === null) created = await deps.post(EPCONV, chain, described(startChannelCallBody(caller, thread, offer)));
    else if ('ring' in join) created = await deps.post(EPCONV, chain, described(placeCallBody(caller, join.ring, thread, offer, deps.id())));
    else {
      const controller = (await deps.post(EPCONV, chain, joinMeetingBody(caller, join))).conversationController;
      if (typeof controller !== 'string') throw new Error('call_join_failed');
      created = await deps.post(controller, chain, described(joinMeetingCallBody(caller, join, offer)));
    }
  } catch (error) {
    pushes.stop();
    throw error;
  }
  if (join !== null && 'ring' in join && join.ring.length > 0) engine.progress?.('ringing');
  new RunningCall(deps, engine, { caller, chain, created, layout, invited: join !== null && 'ring' in join ? join.ring.length : 0 }, pushes).start();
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

/** Answers a ringing call on `engine`; then the call runs as a placed one. */
export async function answerExternalCall(deps: CallDeps, engine: ExternalCallEngine, ring: TeamsAnswering): Promise<void> {
  (await takeCall(deps, engine, ring, true)).start();
}

/** Takes the call `ring` invites to: attaches a new endpoint to it, answers its offer and accepts it. With `opening` on a new voice session, else on the running one's, whose connection this call takes over. */
async function takeCall(deps: CallDeps, engine: ExternalCallEngine, ring: TeamsAnswering, opening: boolean): Promise<RunningCall> {
  const { answerOffer } = engine;
  if (answerOffer === undefined) throw new Error('call_not_answerable');
  const caller = newCaller(deps, ring.participant);
  const chain = deps.id();
  const pushes = listen(deps);
  let step: CallRefused['step'] = 'attach';
  let created: Doc | null = null;
  try {
    const answer = await deps.post(ring.attach, chain, attachBody(caller, ring.conversation, ring.offer !== null));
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
      if (!group && typeof links.progress === 'string') void deps.post(links.progress, chain, ringingBody(caller)).catch(() => {});
      await engine.start(caller.endpoint, { iceServers: await relaysOf(deps) });
    }
    step = 'media';
    const local = group || !opening ? await answerOffer(plain, { fresh: true, dataChannel: group ? DATA_LABEL : null }) : await answerOffer(plain);
    if (local === null) throw new Error('call_answer_failed');
    const sending = sendingOf(engine);
    const accepted = await deps.post(links.acceptance, chain, acceptBody(caller, teamsAnswer(local, offer.sdp, sending, layout), offer.mediaLeg, modalities(layout, sending)));
    const leg = takeLinks(legLinksOf(created), legLinksOf(accepted));
    return new RunningCall(deps, engine, { caller, chain, created, layout, answered: true, leg, mediaLeg: offer.mediaLeg }, pushes);
  } catch (error) {
    pushes.stop();
    const leave = (created?.links as Doc | undefined)?.leave;
    if (typeof leave === 'string') await deps.post(leave, chain, leaveBody(caller)).catch(() => {});
    throw new CallRefused(step, statusOf(error), error instanceof Error ? error.message : 'call_answer_failed');
  }
}

/** The call this one was transferred from, kept until this one is taken. */
type Handover = { completion: string | null; leave: string | null; caller: Caller; chain: string };

/** Calls whom a transfer names in place of the running call, which is left once they take the new one. */
async function followTransfer(deps: CallDeps, engine: ExternalCallEngine, transfer: Transfer, from: Omit<Handover, 'completion'>): Promise<RunningCall> {
  if (engine.newOffer === undefined) throw new CallRefused('attach', 0, 'call_not_transferable');
  if (transfer.acceptance !== null) await deps.post(transfer.acceptance, from.chain, TRANSFER_ACCEPTED);
  const caller: Caller = { ...newCaller(deps), surl: from.caller.surl };
  const chain = deps.id();
  const pushes = listen(deps);
  try {
    const plain = await engine.newOffer();
    if (plain === null) throw new Error('call_offer_missing');
    const layout = new Layout();
    const created = await deps.post(EPCONV, chain, placeTransferredBody(caller, transfer, teamsOffer(plain, sendingOf(engine), layout), deps.id()));
    return new RunningCall(deps, engine, { caller, chain, created, layout, invited: 1, handover: { ...from, completion: transfer.completion } }, pushes);
  } catch (error) {
    pushes.stop();
    if (transfer.completion !== null) await deps.post(transfer.completion, from.chain, transferCompletedBody(TRANSFER_FAILED)).catch(() => {});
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
    const live = (list: readonly Source[]) => list.some((s) => s.screen && s.live);
    if (live(before) && !live(after)) for (const stream of screens) this.streams.add(stream);
    else if (!live(before) && live(after)) this.streams.clear();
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

/** A group call's media server, spoken to on the data channel: which video it sends on which section. */
type Group = { channel: Channel; routing: Routing };

/** A call Teams took, as its run takes it over. */
type Taken = {
  caller: Caller; chain: string; created: Doc; layout: Layout;
  /** Whether the other side took the call already: one answered here. */
  answered?: boolean;
  leg?: LegLinks;
  mediaLeg?: string | null;
  /** How many people it rings. */
  invited?: number;
  handover?: Handover | null;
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
  private keeping: ReturnType<typeof setTimeout> | undefined;
  private keepEvery = keepAliveMs(null);
  private keepFailures = 0;
  private readonly roster = new Map<string, { name: string; muted: boolean }>();
  private readonly order = new RosterOrder();
  private readonly sources = new Map<string, Source[]>();
  private readonly retired = new RetiredScreens();
  /** Whether the roster showed this endpoint; one it no longer names is gone only once its leg says so too. */
  private listed = false;
  private group: Group | null = null;
  private shown: Video[] = [];
  private sentNow = NOT_SENDING;
  private readonly told = { sent: NOT_SENDING, wanted: NOT_SENDING, refusals: 0, again: 0, request: 1, cameraDescribed: false, shares: 0 };
  private readonly microphone = new Microphone();
  private waiting: [string, Renewal] | null = null;
  /** Whether another call is being placed on the engine: its offer is not this one's. */
  private handing = false;
  private sharing = false;
  private offered: { at: number; renewal: Renewal; sharingBefore: boolean } | null = null;
  private offers = 0;
  private offerAgain: number | null = null;
  private readonly acknowledged = new Set<string>();

  private readonly deps: CallDeps;
  private voicemail = false;
  private readonly engine: ExternalCallEngine;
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
    this.handover = taken.handover ?? null;
  }

  start(): void {
    const { engine } = this;
    const subscribe = this.link('subscribe');
    if (subscribe !== null) void this.holdLease(subscribe);
    const metadata = this.link('updateEndpointMetadata');
    if (metadata !== null) void this.deps.put(metadata, this.chain, endpointMetadataBody(this.caller)).catch(() => {});
    if (!this.answered) this.ringing = setTimeout(() => { if (!this.answered) this.end('no_answer', true); }, RINGING_MS);
    this.check = setInterval(() => { if (!this.stepping) this.step(() => this.due()); }, CHECK_MS);
    this.unsubscribe = [
      engine.offers?.((sdp, made) => {
        if (this.handing) return;
        const renewal: Renewal = made?.fresh ? 'fresh' : made?.restart ? 'restart' : 'change';
        if (!this.answered) this.waiting = [sdp, renewal];
        else this.step(() => this.offer(sdp, renewal));
      }) ?? (() => {}),
      engine.sent?.((now) => { this.sentNow = now; this.step(() => this.tell()); }) ?? (() => {}),
      engine.spoken?.(() => this.step(() => this.speak(false))) ?? (() => {}),
      this.deps.over?.((over) => {
        const own = this.created.conversationController;
        if (this.answeredAt === null || Date.now() - this.answeredAt < SETTLED_MS) return;
        if (typeof own === 'string' && sameConversation(over, own)) this.step(async () => this.end('remote_ended', false));
      }) ?? (() => {}),
    ];
    if (this.answered) {
      this.step(async () => {
        await this.register();
        await this.settled();
        await this.speak(false);
      });
    }
    this.pushes.attach((envelope) => {
      if (this.done || !isCallCallback(envelope, this.caller.endpoint)) return;
      const event = callPushEvent(envelope);
      this.step(() => this.take(event));
    });
    void engine.left().then(() => this.end(null, true));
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

  /** Posts on the call; false when refused, for a step the call goes on without. */
  private async post(link: string, body: Doc): Promise<boolean> {
    try {
      await this.deps.post(link, this.chain, body);
      return true;
    } catch {
      return false;
    }
  }

  private async holdLease(first: string): Promise<void> {
    const sleep = this.deps.sleep ?? ((ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)));
    let url = first;
    let failures = 0;
    while (!this.done) {
      try {
        url = nextSubscription(await this.deps.poll(url, this.chain)) ?? url;
        failures = 0;
      } catch {
        if (++failures > 5) return;
        await sleep(2000);
      }
    }
  }

  /** Stops following the call, leaving the engine to whatever goes on. */
  private stop(): boolean {
    if (this.done) return false;
    this.done = true;
    clearTimeout(this.ringing);
    clearTimeout(this.keeping);
    clearInterval(this.check);
    clearInterval(this.heartbeat);
    this.pushes.stop();
    for (const unsubscribe of this.unsubscribe) unsubscribe();
    return true;
  }

  /** Ends the call here: the window told `reason`, and with `leave` Teams told too. */
  private end(reason: string | null, leave: boolean): void {
    if (!this.stop()) return;
    if (reason !== null) void this.engine.ended(reason);
    const link = this.link('leave');
    if (leave && link !== null) void this.post(link, leaveBody(this.caller));
    void this.handOver(TRANSFER_UNANSWERED);
  }

  /** What time alone makes due: the socket's route moved, an offer unanswered, or something told again. */
  private async due(): Promise<void> {
    const route = this.deps.route?.() ?? null;
    if (route !== null && route !== this.caller.surl) {
      this.caller.surl = route;
      await this.register();
      await this.renewNotifications();
    }
    if (this.offered !== null && Date.now() - this.offered.at > ANSWER_MS) await this.withdraw(true);
    if (this.offerAgain !== null && this.offerAgain <= Date.now()) {
      this.offerAgain = null;
      await this.engine.offerAgain?.();
    }
    await this.tell();
    await this.speak(true);
  }

  private async renewNotifications(): Promise<void> {
    const link = this.link('notificationLinks');
    if (link !== null) await this.post(link, notificationLinksBody(this.caller));
  }

  private keepAlive(every: number): void {
    if (this.done) return;
    clearTimeout(this.keeping);
    this.keeping = setTimeout(() => {
      const leg = this.leg.callLeg;
      if (this.done || leg === null) return;
      void this.renewNotifications();
      this.deps.post(leg, this.chain, KEEP_ALIVE_BODY).then(
        () => { this.keepFailures = 0; this.keepAlive(this.keepEvery); },
        (error: unknown) => {
          if ([404, 410].includes(statusOf(error))) {
            if (this.leg.callLeg === leg) this.leg = { ...this.leg, callLeg: null };
            return;
          }
          this.keepFailures += 1;
          const again = keepAliveRetryMs(this.keepFailures);
          if (again === null) this.keepFailures = 0;
          this.keepAlive(again === null ? this.keepEvery : Math.min(again, this.keepEvery));
        },
      );
    }, every);
  }

  private async register(): Promise<void> {
    const leg = this.leg.callLeg;
    if (leg === null) return;
    this.keepFailures = 0;
    await this.post(leg, registerOnLegBody(this.caller));
    this.keepAlive(this.keepEvery);
  }

  private async takeLinks(newer: LegLinks): Promise<void> {
    const before = this.leg.callLeg;
    this.leg = takeLinks(this.leg, newer);
    if (this.leg.callLeg !== before) await this.register();
  }

  /** The media negotiated anew: the media server greeted or asked again, what this side sends told, the others' videos shown. */
  private async settled(): Promise<void> {
    if (this.group === null && this.layout.group) await this.greet();
    else await this.route();
    await this.tell();
    await this.showVideos();
  }

  private async greet(): Promise<void> {
    const { engine } = this;
    const address = dataStream(this.layout);
    if (address === null || engine.sendData === undefined) return;
    const group: Group = { channel: new Channel(address), routing: new Routing() };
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
    const slots = videoSlots(this.layout);
    for (const [stream, source, screen] of group.routing.plan(slots, this.sources)) {
      const request = group.channel.request(stream, source, screen);
      const mid = slots.find((slot) => slot.streamId === stream)?.mid ?? null;
      if (this.leg.channelParameters !== null && mid !== null) await this.post(this.leg.channelParameters, requestVideoBody(mid, request));
      else if (this.leg.videoControl !== null) await this.post(this.leg.videoControl, controlVideoBody(request));
      await this.engine.sendData?.(group.channel.sr(request));
    }
  }

  /** Tells Teams each change of what this side sends in a group call, as its web client does: the camera's capabilities before it first goes out, the sharer before a share, then every section's direction. */
  private async tell(): Promise<void> {
    const { told } = this;
    const now = this.sentNow;
    if (now.camera !== told.wanted.camera || now.screen !== told.wanted.screen) Object.assign(told, { wanted: now, refusals: 0, again: 0 });
    const descriptions = this.leg.mediaDescriptions;
    if (!this.answered || !this.layout.group || descriptions === null || told.again > Date.now() || told.refusals >= TELLINGS) return;
    for (const [step, label] of sendingSteps(told.sent, now)) {
      const starting = label === 'screen' && step.screen;
      if (label === 'camera' && step.camera && !told.cameraDescribed) {
        told.cameraDescribed = true;
        const mid = ownMid(this.layout, 'camera');
        if (this.leg.channelParameters !== null && mid !== null) await this.post(this.leg.channelParameters, cameraCapabilitiesBody(mid, 1));
      }
      const sharer = this.link('updateParticipantProperties');
      if (starting && sharer !== null) {
        told.shares += 1;
        await this.post(sharer, screenSharerBody(this.caller, told.shares, this.deps.id()));
      }
      told.request += 1;
      try {
        await this.deps.post(descriptions, this.chain, updateMediaDescriptionsBody(this.caller, mediaDescriptions(this.layout, step), label === 'screen', told.request));
      } catch (error) {
        told.refusals = [406, 491].includes(statusOf(error)) ? told.refusals + 1 : TELLINGS;
        told.again = Date.now() + CHECK_MS;
        if (told.refusals >= TELLINGS && starting) await this.engine.screenFailed?.();
        return;
      }
      told.sent = step;
      told.refusals = 0;
    }
  }

  private async showVideos(): Promise<void> {
    const member = this.roster.size === 1 ? [...this.roster.keys()][0]! : null;
    const videos = this.group !== null ? this.group.routing.shown(videoSlots(this.layout))
      : member === null ? [] : remoteVideos(this.layout).filter(([stream, label]) => label !== 'screen' || !this.retired.hides(stream)).map(([stream, label]) => ({ stream, member, screen: label === 'screen' }));
    if (JSON.stringify(videos) === JSON.stringify(this.shown)) return;
    this.shown = videos;
    await this.engine.videos?.(videos);
  }

  /** Tells the others whether this side's microphone is muted. */
  private async speak(repeat: boolean): Promise<void> {
    if (!this.answered || this.engine.microphone === undefined) return;
    const muted = !this.engine.microphone();
    if (!muted && this.microphone.silenced) {
      this.microphone.silenced = false;
      const unmute = conversationLink(this.created, 'unmute');
      if (unmute !== null) await this.post(unmute, askUnmuteBody(this.caller));
    }
    const link = conversationLink(this.created, 'updateEndpointState');
    if (link === null) return;
    const sequence = this.microphone.tell(muted, repeat);
    if (sequence !== null) await this.post(link, microphoneStateBody(this.caller, muted, sequence, this.layout.group));
  }

  /** This side's own new offer to Teams: its camera or screen started or stopped, or its connection is restarted. */
  private async offer(sdp: string, renewal: Renewal): Promise<void> {
    this.offerAgain = null;
    const sending = sendingOf(this.engine);
    const link = this.leg.renegotiation ?? legLinksOf(this.created).renegotiation;
    if (link === null) {
      await this.engine.offerRejected?.();
      if (sending.screen && !this.sharing) await this.engine.screenFailed?.();
      return;
    }
    if (renewal === 'fresh') this.renew(this.layout.group ? Layout.group() : new Layout());
    const offer = teamsOffer(sdp, sending, this.layout);
    this.offered = { at: Date.now(), renewal, sharingBefore: this.sharing };
    const screen = this.sharing !== sending.screen;
    this.sharing = sending.screen;
    const body = renegotiateBody(this.caller, offer, this.mediaLeg, modalities(this.layout, sending), screen, renewal);
    if (renewal === 'fresh' && this.layout.group) describeMedia(body, mediaDescriptions(this.layout, NOT_SENDING));
    try {
      await this.deps.post(link, this.chain, body);
    } catch (error) {
      await this.withdraw(statusOf(error) === 491);
    }
  }

  private renew(layout: Layout): void {
    this.layout = layout;
    this.group = null;
    this.told.sent = NOT_SENDING;
  }

  /** Takes this side's last offer back; with `again` it goes out anew, the other negotiation given the time to end. */
  private async withdraw(again: boolean): Promise<void> {
    this.layout.withdraw();
    const { offered, sharing } = this;
    if (offered === null) return;
    this.offered = null;
    this.sharing = offered.sharingBefore;
    if (again && offered.renewal === 'change' && this.offers < OFFERS && this.engine.offerAgain !== undefined) {
      this.offers += 1;
      this.offerAgain = Date.now() + 200 + Math.random() * 1300;
      return;
    }
    this.offers = 0;
    await this.engine.offerRejected?.();
    if (sharing && !offered.sharingBefore) await this.engine.screenFailed?.();
  }

  private async take(event: CallPushEvent): Promise<void> {
    switch (event.kind) {
      case 'negotiation': return this.answer(event);
      case 'accepted': return this.accept(event);
      case 'relinked': return this.takeLinks(event.links);
      case 'rejected': return this.withdraw(event.crossed);
      case 'roster': return this.takeRoster(event);
      case 'progress':
        if (!this.answered && !this.layout.group) {
          this.voicemail = event.status === 'voicemail';
          this.engine.progress?.(event.status);
        }
        return;
      case 'signallingFailure': return this.end('teams_signalling', false);
      case 'notComing':
        this.refused += 1;
        if (!this.answered && this.invited > 0 && this.refused >= this.invited) this.end('no_answer', true);
        return;
      case 'ended': return this.end(event.moved ? 'duplicate_identity' : 'remote_ended', false);
      case 'replaced': return this.giveWay(takeCall({ ...this.deps, surl: this.caller.surl }, this.engine, event.answer, false), true);
      case 'transferred': {
        this.handing = true;
        const from = { leave: this.link('leave'), caller: this.caller, chain: this.chain };
        return this.giveWay(followTransfer(this.deps, this.engine, event.transfer, from), false);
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
    this.handover = null;
    if (this.done) next.end(null, true);
    else {
      this.end(null, leave);
      next.start();
    }
  }

  private async answer(event: Negotiation): Promise<void> {
    this.caller.sdpType = event.sdpType ?? this.caller.sdpType;
    this.layout.withdraw();
    this.offerAgain = null;
    if (this.offered !== null) { this.sharing = this.offered.sharingBefore; this.offered = null; }
    this.mediaLeg = event.mediaLeg ?? this.mediaLeg;
    await this.takeLinks(event.links);
    const local = await this.localAnswer(event.sdp, event.fresh);
    if (this.done) return;
    if (local === null) {
      if (event.rejection !== null) await this.post(event.rejection, negotiationFailureBody(this.caller));
      return;
    }
    const sending = sendingOf(this.engine);
    const answer = teamsAnswer(local, event.sdp, sending, this.layout);
    await this.post(event.answerLink, answerNegotiationBody(this.caller, answer, this.mediaLeg, modalities(this.layout, sending), event.fresh, event.escalation));
    await this.settled();
  }

  /** The engine's answer to Teams' new offer, a `fresh` one on a new connection; null when it cannot. */
  private async localAnswer(sdp: string, fresh: boolean): Promise<string | null> {
    const layout = !fresh ? this.layout.copy() : fromMediaServer(sdp) ? Layout.group() : new Layout();
    const plain = plainOffer(sdp, layout);
    if (plain === null || this.engine.answerOffer === undefined) return null;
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
      const answer = event.sdp === null ? null : plainAnswer(event.sdp, this.layout);
      if (answer === null) return;
      await this.engine.answer(answer);
      this.offered = null;
      this.offers = 0;
      if (event.acknowledge !== null) await this.post(event.acknowledge, {});
      return this.settled();
    }
    // A media server's answer is the call's; a person's client answers before they pick up.
    if (event.early && !this.answered && !this.layout.group) {
      this.early = event.sdp;
      await this.takeLinks(event.links);
      if (event.acknowledge !== null) await this.post(event.acknowledge, {});
      return;
    }
    const pickedUp = !this.answered;
    if (pickedUp) {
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
      const answer = await this.deps.post(event.acknowledge, this.chain, acknowledgeBody(this.caller)).catch(() => null);
      if (answer !== null) {
        this.acknowledged.add(event.acknowledge);
        this.leg = takeLinks(this.leg, { ...legLinksOf(answer), callLeg: null });
      }
    }
    await this.takeLinks(event.links);
    await this.settled();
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
    if (from.completion !== null) await this.deps.post(from.completion, from.chain, transferCompletedBody(code)).catch(() => {});
    if (from.leave !== null) await this.deps.post(from.leave, from.chain, leaveBody(from.caller)).catch(() => {});
  }

  private async takeRoster(event: Extract<CallPushEvent, { kind: 'roster' }>): Promise<void> {
    const changes = this.order.take(event.changes, event.sequence);
    if (changes === null) return;
    if (event.full) {
      const named = new Set(event.changes.map((c) => c.mri.toLowerCase()));
      for (const mri of [...this.roster.keys()]) if (!named.has(mri.toLowerCase())) { this.roster.delete(mri); this.sources.delete(mri); }
    }
    for (const change of changes) {
      if (change.mri.toLowerCase() === this.caller.mri.toLowerCase()) await this.toldOfSelf(change);
      else if (change.present) {
        this.retired.roster(this.sources.get(change.mri) ?? [], change.sources, remoteVideos(this.layout).filter(([, label]) => label === 'screen').map(([stream]) => stream));
        this.sources.set(change.mri, change.sources);
        this.roster.set(change.mri, { name: change.name, muted: change.muted });
      } else {
        this.sources.delete(change.mri);
        this.roster.delete(change.mri);
      }
    }
    if (this.done) return;
    await this.route();
    await this.engine.roster([...this.roster].map(([id, { name, muted }]) => ({ id, name, muted })));
    await this.showVideos();
  }

  /** The roster's word on this account. It may name only what changed, so an endpoint it no longer names is gone only once its leg says so too. */
  private async toldOfSelf(change: RosterChange): Promise<void> {
    if (change.endpoints.some((id) => id.toLowerCase() === this.caller.endpoint.toLowerCase())) {
      this.listed = true;
      if (this.microphone.silences(change.serverMuted) && this.engine.microphone?.()) await this.engine.setMicrophone?.(false);
      return;
    }
    if (!this.listed) return;
    this.listed = false;
    if (this.leg.callLeg === null) return;
    try {
      await this.deps.post(this.leg.callLeg, this.chain, KEEP_ALIVE_BODY);
    } catch (error) {
      if ([404, 406, 410].includes(statusOf(error))) this.end(change.present ? 'duplicate_identity' : 'remote_ended', false);
    }
  }
}
