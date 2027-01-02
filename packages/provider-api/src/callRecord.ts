/**
 * What each native Teams call did, one text file a call, for its user to copy
 * from the settings ("Copy call report") when a call went wrong. Mirrors
 * `apps/desktop/crates/rv-core/src/call_record.rs`.
 *
 * A line only takes this file's own words and numbers (`Fact`), so that no
 * name, account, chat, address, link or key can reach a report meant to be sent.
 */

/** How many calls are kept. */
const KEPT = 50;
/** Past this size a call's samples are no longer written; its steps still are. */
const SAMPLES_CAP = 200 * 1024;
/** How much a report takes, the newest calls first. */
const REPORT_CAP = 256 * 1024;

const STEPS = [
  'acceptance', 'acknowledgement', 'address', 'answer before the pick-up', "answer's acknowledgement", 'attach', 'call leg', 'call request',
  "camera's capabilities", 'candidates gathered', 'candidates sent', "early answer's acknowledgement", 'end', 'endpoint metadata',
  'goes on in the call it is transferred to', 'goes on in the call replacing it', 'group call', 'keep-alive', 'lease', 'leave',
  "leaving the transferred call", 'media', 'media connection', 'media descriptions', 'media engine', 'media path, here to there', 'microphone',
  'new offer', "new offer's answer", 'not placed', 'notification links', 'offers again', 'own share', 'own share sent', 'picked up', 'progress',
  'refusal', 'relays', 'ringing told', 'rings', 'screen sharer', 'socket', 'someone called is not coming', "Teams' offer",
  'Teams offers', 'their share', 'their share received', 'transferred call request', "transfer's acceptance", "transfer's outcome", 'unmute', 'video request',
] as const;

/** The reasons and codes other parts name with a string; any other is not repeated. */
const KNOWN = [
  'attribute_failed', 'answered_elsewhere', 'at_capacity', 'busy', 'camera_ended', 'camera_unavailable', 'cancelled', 'client_initiated',
  'connect_failed', 'connection_closed', 'connection_failed', 'connection_lost', 'declined', 'device_lost', 'device_not_found',
  'duplicate_identity', 'left', 'media_refused', 'meeting_ended', 'microphone_unavailable', 'no_answer', 'not_allowed', 'not_found', 'other',
  'refused', 'remote_ended', 'removed', 'screen_cancelled', 'screen_ended', 'screen_unavailable', 'stopped ringing', 'Teams takes', 'teams_signalling',
  'terminated', 'timed_out', 'transfer_unknown', 'transferred', 'transport_replaced', 'unavailable', 'video_declined', 'voice_timeout', 'voice_unavailable',
  'call_answer_failed', 'call_attach_failed', 'call_join_failed', 'call_link_invalid', 'call_not_answerable', 'call_not_placeable', 'call_not_running',
  'call_not_transferable', 'call_offer_invalid', 'call_offer_missing', 'call_transfer_failed', 'no_offer',
] as const;

const WORDS = [
  '1:1', 'accepted by Teams', 'announced', 'answered', 'asked', 'asked for again', 'back', 'by Teams', 'by the app', 'by the media engine', 'by the user',
  'can be answered here', 'cannot be answered', 'cannot be answered here', 'changed', 'changes the videos', 'closed', 'connected', 'connecting', 'crossed another one',
  'disconnected', 'failed', 'forwarded', 'given up', 'group', 'host', 'joins the running call or meeting', 'first picture', 'lost', 'microphone heard',
  'microphone muted', 'microphone silent', 'never answered', 'new', 'no address to announce it', 'no link', 'no more pictures', 'no response', 'none', 'none in time', 'ok', 'on a new connection',
  'on this connection', 'over', 'phone', 'prflx', 'ready', 'refused by Teams', 'relay', 'restarts the connection', 'ringing', 'rings a group', 'shown by the roster',
  'sound heard', 'sound silent', 'srflx', 'starts a channel call', "stopped by someone else's", 'stopped by a hold', 'stopped here', 'tcp', 'tls', 'udp', 'unlisted', 'voicemail',
] as const;

const KINDS = ['host/udp', 'host/tcp', 'srflx/udp', 'srflx/tcp', 'prflx/udp', 'prflx/tcp', 'relay/udp', 'relay/tcp'] as const;

type Step = (typeof STEPS)[number];
type Known = (typeof KNOWN)[number] | 'unlisted';
type Word = (typeof WORDS)[number] | Known;
type Count = (typeof KINDS)[number] | 'blocks' | 'code' | 'kbps' | 'lost' | 'obtained' | 'rate' | 'received' | 'round_trip_ms' | 'sent' | 'status' | 'sub_code';
/** What a line may say besides its step. */
export type Fact = Word | readonly [Count, number] | { readonly width: number; readonly height: number };

/** Who ended a call: the person here, this app giving up, the media engine, Teams or whoever is on the other side. */
export type By = 'by the user' | 'by the app' | 'by the media engine' | 'by Teams';

export type Picture = { width: number; height: number; rate: number };
/** What a call's media did over the last seconds. */
export type MediaSample = {
  sent: number; received: number; lost: number; roundTripMs?: number | null; microphoneSilent: boolean; soundSilent: boolean;
  /** The selected pair: `host`, `srflx`, `prflx` or `relay` at each end, and `udp`, `tcp` or `tls`. */
  path?: { local: string; remote: string; transport: string } | null;
  screenSent?: Picture | null; screenReceived?: Picture | null;
};
/** What the voice engine tells of a call's media, for its record. */
export type MediaNews =
  | { kind: 'state'; state: string }
  /** The first picture of a shared screen, `own` or the other side's; its last without a size. */
  | { kind: 'picture'; own: boolean; width: number; height: number }
  /** In a call a media server carries, about every second while the others' screen is asked for: what came of it since the connection opened. */
  | { kind: 'screen'; pictures: number; packets: number }
  | { kind: 'sample'; sample: MediaSample };

/** Where the records go, a text each, under names that sort by age. */
export type CallRecordStore = {
  names: () => string[];
  read: (name: string) => string;
  append: (name: string, text: string) => void;
  remove: (name: string) => void;
  /** The app's version and platform. */
  app: string;
};

let store: CallRecordStore | null = null;

/** Until this is called a call leaves no record. */
export function keepCallRecords(to: CallRecordStore | null): void {
  store = to;
}

const oneOf = <T extends string>(words: readonly T[], word: string): T | 'unlisted' => words.find((known) => known === word) ?? 'unlisted';
const known = (word: string): Known => oneOf(KNOWN, word);

/** How a request went: its HTTP status, or this client's own refusal, never what the service said. */
export function outcome(error?: unknown): Fact {
  if (error === undefined) return 'ok';
  const { status, message, code } = error as { status?: unknown; message?: unknown; code?: unknown };
  if (typeof status === 'number' && status > 0) return ['status', status];
  if (code === 'network') return 'no response';
  return known(String(code ?? message));
}

/** The candidates of an SDP by type and transport, with no address. */
export function candidates(sdp: string): Fact[] {
  const counts = new Map<(typeof KINDS)[number], number>();
  for (const line of sdp.split(/\r?\n/)) {
    if (!line.startsWith('a=candidate:')) continue;
    const fields = line.split(/\s+/);
    const kind = oneOf(KINDS, `${fields[7]}/${fields[2]?.toLowerCase()}`);
    if (kind !== 'unlisted') counts.set(kind, (counts.get(kind) ?? 0) + 1);
  }
  const found = KINDS.filter((kind) => counts.has(kind)).map((kind): Fact => [kind, counts.get(kind)!]);
  return found.length === 0 ? ['none'] : found;
}

const whole = (n: number) => (Number.isFinite(n) ? Math.round(n) : 0);

function say(fact: Fact): string {
  if (typeof fact === 'string') return fact;
  return 'width' in fact ? `${whole(fact.width)}x${whole(fact.height)}` : `${fact[0]}=${whole(fact[1])}`;
}

/** One call's record, from its first step to its end. */
export class CallRecord {
  private readonly started: number;
  private readonly name: string;
  private readonly to: CallRecordStore | null;
  private over = false;
  private written = 0;
  private readonly ends: (() => void)[] = [];
  /** The last facts of each step noted only when they change. */
  private readonly last = new Map<Step, string>();

  constructor(direction: 'outgoing' | 'incoming') {
    this.to = store;
    this.started = Date.now();
    const id = Math.floor(Math.random() * 2 ** 32).toString(16).padStart(8, '0');
    this.name = `${String(this.started).padStart(13, '0')}-${id}.txt`;
    this.keep((to) => {
      const names = to.names().sort();
      for (const old of names.slice(0, Math.max(0, names.length - KEPT + 1))) to.remove(old);
    });
    const at = new Date(this.started).toISOString().slice(0, 19).replace('T', ' ');
    this.write(`call ${id}, ${direction}, ${at} UTC, rocket-vibe ${this.to?.app ?? ''}\n`);
  }

  /** A record that cannot be written must not touch the call. */
  private keep(run: (to: CallRecordStore) => void): void {
    if (this.to === null) return;
    try { run(this.to); } catch { /* no record */ }
  }

  private write(text: string): void {
    this.keep((to) => to.append(this.name, text));
    this.written += text.length;
  }

  private line(step: Step, facts: readonly Fact[]): void {
    const at = ((Date.now() - this.started) / 1000).toFixed(3).padStart(9);
    this.write(`${at} ${step}${facts.length === 0 ? '' : `: ${facts.map(say).join(', ')}`}\n`);
  }

  step(step: Step, ...facts: Fact[]): void {
    if (!this.over) this.line(step, facts);
  }

  /** A step that repeats all along the call: noted when it goes otherwise than the last time. */
  held(step: Step, ...facts: Fact[]): void {
    const said = facts.map(say).join(', ');
    if (this.over || this.last.get(step) === said) return;
    this.last.set(step, said);
    this.line(step, facts);
  }

  /** What the voice engine says of the media, `muted` the microphone here. */
  media(news: MediaNews, muted: boolean): void {
    if (this.over || news.kind === 'screen') return;
    if (news.kind === 'state') this.step('media connection', oneOf(WORDS, news.state));
    else if (news.kind === 'sample') this.sample(news.sample, muted);
    else if (news.width === 0) this.step(news.own ? 'own share' : 'their share', 'no more pictures');
    else this.step(news.own ? 'own share' : 'their share', 'first picture', { width: news.width, height: news.height });
  }

  private sample(sample: MediaSample, muted: boolean): void {
    const { path } = sample;
    if (path) this.held('media path, here to there', oneOf(WORDS, path.local), oneOf(WORDS, path.remote), oneOf(WORDS, path.transport));
    if (this.written > SAMPLES_CAP) return;
    const facts: Fact[] = [['sent', sample.sent], ['received', sample.received], ['lost', sample.lost]];
    if (sample.roundTripMs != null) facts.push(['round_trip_ms', sample.roundTripMs]);
    facts.push(muted ? 'microphone muted' : sample.microphoneSilent ? 'microphone silent' : 'microphone heard', sample.soundSilent ? 'sound silent' : 'sound heard');
    this.line('media', facts);
    for (const [step, picture] of [['own share sent', sample.screenSent], ['their share received', sample.screenReceived]] as const) {
      if (picture) this.line(step, [{ width: picture.width, height: picture.height }, ['rate', picture.rate]]);
    }
  }

  /** Runs `run` once the call is over. */
  atEnd(run: () => void): void {
    if (this.over) run();
    else this.ends.push(run);
  }

  /** The last line: only the first end counts. `codes` are Teams' own. */
  end(by: By, reason: string, codes?: { code: number; subCode: number }): void {
    if (this.over) return;
    this.over = true;
    this.line('end', [by, known(reason), ...(codes === undefined ? [] : [['code', codes.code], ['sub_code', codes.subCode]] as const)]);
    for (const run of this.ends.splice(0)) run();
  }
}

/** The calls kept here, the newest first, as text to send; null without any. */
export function callReport(): string | null {
  if (store === null) return null;
  let report = '';
  for (const name of store.names().sort().reverse()) {
    let call: string;
    try { call = store.read(name); } catch { continue; }
    if (report !== '' && report.length + call.length >= REPORT_CAP) break;
    report += report === '' ? call : `\n${call}`;
  }
  return report === '' ? null : report;
}
