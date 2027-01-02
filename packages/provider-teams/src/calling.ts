/**
 * Teams' calling stack, carried by the voice engine: the app speaks the
 * signalling over the account's tokens and socket, the engine offers and carries
 * the media. Its SDP dialect against plain WebRTC's, what its pushes carry and the
 * bodies it wants; the call's run is running.ts. Mirrors `calling.rs` and `sdp.rs` in crates/rv-teams; brain/architecture/native-calls.md.
 */

import type { IceServer } from '@rocket-vibe/provider-api/calls';
import { pushedBody } from './gzip.ts';
import type { ScreenWish } from '@rocket-vibe/provider-api/calls';
import { wishesOf, type Source, type VideoSlot } from './datachannel.ts';

export type { Source, VideoSlot } from './datachannel.ts';

/** Whether two links name the same conversation (`.../conv/<id>/...`), whichever proxy or query they went through. */
export function sameConversation(a: string, b: string): boolean {
  const id = (url: string) => /\/conv\/([^/?]+)/.exec(url)?.[1] ?? null;
  return id(a) !== null && id(a) === id(b);
}

export type Doc = Record<string, unknown>;

export const ECHO_BOT = 'cf28171e-fcfd-47e4-a1d6-79460b0b3ca0';
export const EPCONV = 'https://api.flightproxy.teams.microsoft.com/api/v2/epconv';
/** Where the relays' credentials come from (`relayConfig.Service.tokenUrl` of Teams' web client config), on the calling bearer. */
export const RELAY_TOKENS = 'https://teams.microsoft.com/trap/tokens';
/** The relays Teams' web client uses (`relayConfig.Relay.Turn.fqdns`). */
const RELAY = 'default.relay.teams.microsoft.com';

/**
 * The relays of a `trap/tokens` answer (`{tokens: [{username, password}]}`), as Teams'
 * web client gives them to its peer connection: UDP 3478, TCP 443 and TLS 443, so a
 * network that lets no UDP out still carries the call.
 */
export function relayServers(tokens: Doc): IceServer[] {
  const urls = [`turn:${RELAY}:3478?transport=udp`, `turn:${RELAY}:443?transport=tcp`, `turns:${RELAY}:443`];
  const list = Array.isArray(tokens.tokens) ? (tokens.tokens as Doc[]) : [];
  return list.flatMap((t) => (typeof t?.username === 'string' && typeof t.password === 'string'
    ? [{ urls: [...urls], username: t.username, credential: t.password }] : []));
}
export const CALL_CLIENT = 'SkypeSpaces/1415/26100212018/os=linux; osVer=undefined; deviceType=computer; browser=chrome';

/**
 * Teams' SDP dialect against plain WebRTC's (`sdp.rs` in crates/rv-teams). Teams
 * names a section by its `a=label` (`main-audio`, `main-video` for the cameras,
 * `applicationsharing-video` for a shared screen) and renumbers the `a=mid`s from
 * one offer to the next, while libwebrtc keeps every section it negotiated in its
 * place under its own mid. A `Layout` holds a call's plain sections across its
 * negotiations: the audio stays in its section whatever mid Teams gives it, a
 * video section under a mid the call has not seen becomes a section of its own,
 * and a section Teams no longer lists is refused. On Teams' side the media line
 * names a real address from a candidate: port 9 and `0.0.0.0` read as disabled media.
 * Its `m=x-data` section is a plain SCTP data channel under another name: a group
 * call's media server takes its requests on it (datachannel.ts), and names each
 * section's stream in its answer (`a=x-source-streamid`).
 */

/** What a Teams section carries. */
export type Label = 'audio' | 'camera' | 'screen';

const LABELS: Record<Label, string> = { audio: 'main-audio', camera: 'main-video', screen: 'applicationsharing-video' };

const labelOf = (name: string): Label | null => (Object.keys(LABELS) as Label[]).find((l) => LABELS[l] === name) ?? null;

/** What this side sends now: a section of its own camera or screen that sends nothing is told to Teams as not sending. */
export type Sending = { camera: boolean; screen: boolean };

export const NOT_SENDING: Sending = { camera: false, screen: false };

/** The stream id the voice engine gives this side's camera and screen tracks. */
const CAMERA_STREAM = '-camera';
const SCREEN_STREAM = '-screen';

/** A call's sections across its negotiations. */
export class Layout {
  /** The plain SDP libwebrtc last took from the other side, offer or answer: its sections are the call's, in their order. */
  remote = '';
  /** This side's plain offer, waiting for Teams' answer. */
  offered: string | null = null;
  /** What each plain video section carries, by its mid. */
  labels = new Map<string, Label>();
  /** The plain mid of each section of Teams' last offer, by Teams' mid. */
  mids = new Map<string, string>();
  /** The stream id Teams gives each plain section, by its mid. */
  streams = new Map<string, number>();
  /** A group call's: every receiving video section is offered, the last one nothing labelled yet as the shared screen's. */
  group = false;
  /** A group call's video sections that may send, in the offer's order, and what this side's own carry: what `updateMediaDescriptions` tells. */
  described: [string, Label | null][] = [];
  folded = new Map<string, [string, string[]]>();

  /** A group call's layout. */
  static group(): Layout {
    const layout = new Layout();
    layout.group = true;
    return layout;
  }

  copy(): Layout {
    const layout = new Layout();
    layout.remote = this.remote;
    layout.offered = this.offered;
    layout.labels = new Map(this.labels);
    layout.mids = new Map(this.mids);
    layout.streams = new Map(this.streams);
    layout.group = this.group;
    layout.described = [...this.described];
    layout.folded = new Map(this.folded);
    return layout;
  }

  /** Whether an offer of this side's waits for Teams' answer. */
  offering(): boolean {
    return this.offered !== null;
  }

  /** Forgets this side's offer: Teams offered meanwhile, and its answer, should it come, answers an offer the engine rolled back. */
  withdraw(): void {
    this.offered = null;
  }
}

type Section = readonly string[];

const DIRECTIONS = ['sendrecv', 'sendonly', 'recvonly', 'inactive'];

function sdpLines(sdp: string): string[] {
  const out = sdp.split('\n').map((l) => (l.endsWith('\r') ? l.slice(0, -1) : l));
  if (out.at(-1) === '') out.pop();
  return out;
}

const field = (s: Section, at: number) => (s[0]!.startsWith('m=') ? s[0]!.slice(2) : '').split(' ')[at] ?? '';
const kindOf = (s: Section) => field(s, 0);
const isOpen = (s: Section) => field(s, 1) !== '0';
/** The payload types, after the profile. */
const formats = (s: Section) => s[0]!.split(' ').slice(3).join(' ');
const after = (s: Section, prefix: string) => s.find((l) => l.startsWith(prefix))?.slice(prefix.length) ?? null;
const midOf = (s: Section) => after(s, 'a=mid:');
const isDirection = (line: string) => DIRECTIONS.some((d) => line === `a=${d}`);
const directionOf = (s: Section) => s.find(isDirection)?.slice(2) ?? 'sendrecv';
const labelIn = (s: Section) => s.filter((l) => l.startsWith('a=label:')).map((l) => labelOf(l.slice('a=label:'.length))).find((l) => l !== null) ?? null;
const streamOf = (s: Section) => after(s, 'a=msid:')?.split(' ')[0] ?? null;
const ssrcOf = (s: Section) => after(s, 'a=ssrc:')?.split(' ')[0] ?? null;

function audioSource(s: Section): number | null {
  if (kindOf(s) !== 'audio' || !sends(directionOf(s)) || ssrcOf(s) !== null) return null;
  const ranges = s.filter((line) => line.startsWith('a=x-ssrc-range:'));
  if (ranges.length !== 1) return null;
  const match = /^(\d+)-\1$/.exec(ranges[0]!.slice('a=x-ssrc-range:'.length).trim());
  const source = Number(match?.[1]);
  return source > 0 && source <= 0xffffffff ? source : null;
}

function streamIdsOf(s: Section): number[] {
  return s.flatMap((line) => {
    if (!line.startsWith('a=x-source-streamid:')) return [];
    const value = line.slice('a=x-source-streamid:'.length).trim();
    if (!/^\+?\d+$/.test(value)) return [];
    const id = Number(value);
    return id <= 0xffffffff ? [id] : [];
  });
}

const streamIdOf = (s: Section): number | null => streamIdsOf(s).at(-1) ?? null;

function foldedOf(s: Section): [number, string] | null {
  for (const line of s) {
    if (!line.startsWith('a=x-multi-stream:')) continue;
    const n = Number(line.slice('a=x-multi-stream:'.length).split(' ')[0]);
    if (Number.isInteger(n) && n > 1) return [n, line];
  }
  return null;
}

/** This side's own camera or screen, by the stream id the voice engine gives it. */
function own(s: Section): Label | null {
  const stream = streamOf(s);
  if (stream === null) return null;
  if (stream.endsWith(CAMERA_STREAM)) return 'camera';
  if (stream.endsWith(SCREEN_STREAM)) return 'screen';
  return null;
}

/** An SDP's session lines and its sections. */
function split(sdp: string): [string[], string[][]] {
  const head: string[] = [];
  const sections: string[][] = [];
  for (const line of sdpLines(sdp)) {
    if (line.startsWith('m=')) sections.push([line]);
    else if (sections.length > 0) sections.at(-1)!.push(line);
    else head.push(line);
  }
  return [head, sections];
}

/** Whether the side that wrote this direction sends. */
const sends = (direction: string) => direction === 'sendrecv' || direction === 'sendonly';

/** The same direction without this side sending. */
const quiet = (direction: string) => (direction === 'sendrecv' || direction === 'recvonly' ? 'recvonly' : 'inactive');

/** The stream id a video section the other side sends gets on this side. */
const remoteStream = (mid: string) => `teams-${mid}`;

type OfferCandidate = {
  udp: boolean;
  address: string;
  port: string;
  plain: string;
  relay: 'udp' | 'tcpOrTls' | null;
  /** The network of this machine it was found on. */
  network: string;
};

function candidateFields(line: string): OfferCandidate | null {
  if (!line.startsWith('a=candidate:')) return null;
  const fields = line.slice('a=candidate:'.length).split(' ');
  if (fields.length < 6) return null;
  const end = fields.indexOf('generation');
  const named = (name: string) => {
    const at = fields.indexOf(name);
    return at < 0 ? undefined : fields[at + 1];
  };
  // Every relay reads "udp" here: libwebrtc tells how it is reached in the
  // priority's type preference, 2 for UDP, 1 for TCP and 0 for TLS.
  const overUdp = Number(fields[3]) >= 2 * 2 ** 24;
  return {
    udp: fields[2]!.toLowerCase() === 'udp',
    address: fields[4]!,
    port: fields[5]!,
    plain: (end < 0 ? fields : fields.slice(0, end)).join(' '),
    relay: named('typ') !== 'relay' ? null : overUdp ? 'udp' : 'tcpOrTls',
    network: named('network-id') ?? named('raddr') ?? fields[4]!,
  };
}

/** How many candidates a section tells Teams at most: Teams' desktop client refuses a call whose answer lists too many (406, 4122). */
const MOST_CANDIDATES = 12;

/**
 * Which of a section's candidates go when there are too many: a relay reached over
 * UDP and one over TCP or TLS, the first network's own, one of each other network,
 * then the others in order.
 */
function keptCandidates(candidates: readonly OfferCandidate[]): Set<OfferCandidate> {
  const distinct = candidates.filter((c, at) => candidates.findIndex((o) => o.address === c.address && o.port === c.port) === at);
  const home = distinct[0]?.network;
  const direct = distinct.filter((c) => c.relay === null);
  const relay = (via: OfferCandidate['relay']) => {
    const ways = distinct.filter((c) => c.relay === via);
    return ways.find((c) => c.network === home) ?? ways[0];
  };
  const others = direct.filter((c, at) => c.network !== home && direct.findIndex((o) => o.network === c.network) === at);
  const ordered = [relay('udp'), relay('tcpOrTls'), ...direct.filter((c) => c.network === home), ...others, ...distinct];
  return new Set([...new Set(ordered.filter((c) => c !== undefined))].slice(0, MOST_CANDIDATES));
}

/** A local SDP whose sections list at most `MOST_CANDIDATES` UDP candidates each. */
function capped(sdp: string): string {
  const lines = sdpLines(sdp);
  const parsed = lines.map(candidateFields);
  const dropped = new Set<OfferCandidate>();
  let start = 0;
  for (let at = 1; at <= lines.length; at++) {
    if (at < lines.length && !lines[at]!.startsWith('m=')) continue;
    const candidates = parsed.slice(start, at).filter((c): c is OfferCandidate => c !== null && c.udp);
    start = at;
    if (candidates.length <= MOST_CANDIDATES) continue;
    const kept = keptCandidates(candidates);
    for (const c of candidates) if (!kept.has(c)) dropped.add(c);
  }
  return text(lines.filter((_, at) => {
    const candidate = parsed[at];
    return candidate == null || !dropped.has(candidate);
  }));
}

/** The port and address a local SDP's media lines name: its first UDP IPv4 candidate's. */
function mediaAddress(sdp: string): [string, string] {
  const found = sdpLines(sdp).map(candidateFields).find((c) => c !== null && c.udp && !c.address.includes(':'));
  return found ? [found.port, found.address] : ['9', '0.0.0.0'];
}

/** An `a=extmap` line's id and URI. */
const MID_EXTENSION = 'urn:ietf:params:rtp-hdrext:sdes:mid';

function extension(line: string): { id: string; uri: string } | null {
  if (!line.startsWith('a=extmap:')) return null;
  const [first, uri] = line.slice('a=extmap:'.length).split(' ');
  if (first === undefined || uri === undefined) return null;
  return { id: first.split('/')[0] ?? first, uri };
}

const extensions = (sdp: string) => sdpLines(sdp).map(extension).filter((e) => e !== null);

const text = (lines: readonly string[]) => lines.map((l) => `${l}\r\n`).join('');

/** A section of a local SDP in Teams' dialect, as `label` under Teams' `mid`; `direction` replaces its own. */
function teamsSection(section: Section, label: Label, mid: string, [port, address]: [string, string], direction: string | null): string {
  const out = [`m=${kindOf(section)} ${port} RTP/SAVP ${formats(section)}`];
  for (const line of section.slice(1)) {
    if (line.startsWith('c=')) out.push(`c=IN IP4 ${address}`);
    else if (line.startsWith('a=rtcp:')) out.push(`a=rtcp:${port}`);
    else if (line.startsWith('a=extmap:')) out.push(line.replaceAll('/', '\\'));
    else if (line === 'a=rtcp-rsize' && label === 'audio') continue;
    else if (line.startsWith('a=candidate:')) {
      const candidate = candidateFields(line);
      if (candidate?.udp) out.push(`a=candidate:${candidate.plain}`);
    } else if (line.startsWith('a=mid:')) {
      out.push(`a=mid:${mid}`, `a=label:${LABELS[label]}`);
      out.push(label === 'audio' ? 'a=x-signaling-fb:* x-message app recv:dsh' : 'a=x-signaling-fb:* x-message app send:src recv:src,vc');
      const ssrc = ssrcOf(section);
      if (ssrc !== null) out.push(`a=x-ssrc-range:${ssrc}-${ssrc}`);
      else if (directionOf(section) === 'recvonly') out.push('a=x-ssrc-range:1-1');
    } else if (direction !== null && isDirection(line)) out.push(`a=${direction}`);
    else out.push(line);
  }
  return text(out);
}

/** What this side tells Teams of a section of its own camera or screen that sends nothing now; a group call tells it with `updateMediaDescriptions` instead. */
function toldDirection(section: Section, sending: Sending, group: boolean): string | null {
  if (group) return null;
  const label = own(section);
  if (label === null) return null;
  const quietNow = label === 'camera' ? !sending.camera : label === 'screen' ? !sending.screen : false;
  return quietNow ? quiet(directionOf(section)) : null;
}

/**
 * A section of Teams' in plain WebRTC under `mid`: the profile and extension URIs
 * libwebrtc reads (an extension `keep` refuses left out), UDP candidates without
 * their extras, nothing of Teams' own; a video section the other side sends carries `stream`.
 * One under another mid than Teams' goes without the extension naming a packet's mid:
 * libwebrtc drops the packets of a mid it does not know, so they must be told apart by
 * their source.
 */
function plainSection(section: Section, mid: string, stream: string | null, keep: (line: string) => boolean): string {
  const video = kindOf(section) === 'video';
  const moved = video && midOf(section) !== mid;
  const out = [`m=${kindOf(section)} ${field(section, 1)} UDP/TLS/RTP/SAVPF ${formats(section)}`];
  for (const line of section.slice(1)) {
    if (line.startsWith('a=label:') || line.startsWith('a=ptime:')) continue;
    if (line.startsWith('a=mid:')) {
      out.push(`a=mid:${mid}`);
      if (stream !== null) out.push(`a=msid:${stream} ${stream}`);
      continue;
    }
    // Named, a source loses its picture for good: libwebrtc takes a packet that comes
    // while the call is negotiated anew for one of an unnamed source, and wires the
    // stream to where those are shown, which is nowhere then.
    if (video && (line.startsWith('a=msid:') || line.startsWith('a=ssrc'))) continue;
    if (line.startsWith('a=candidate:')) {
      const fields = line.slice('a=candidate:'.length).split(' ');
      if (fields[2]?.toLowerCase() !== 'udp') continue;
      const end = fields.indexOf('MTURNID');
      out.push(`a=candidate:${(end < 0 ? fields : fields.slice(0, end)).join(' ')}`);
      continue;
    }
    if (line.startsWith('a=extmap:')) {
      const plain = line.replaceAll('\\', '/');
      if (keep(plain) && !(moved && extension(plain)?.uri === MID_EXTENSION)) out.push(plain);
      continue;
    }
    out.push(line);
  }
  const source = audioSource(section);
  if (source !== null) out.push(`a=ssrc:${source} cname:teams-audio`);
  return text(out);
}

/** A plain section refused: port 0, nothing sent or received. */
function closed(section: Section): string {
  const out = [`m=${kindOf(section)} 0 ${field(section, 2)} ${formats(section)}`];
  for (const line of section.slice(1)) {
    if (line.startsWith('a=msid:') || line.startsWith('a=candidate:') || line.startsWith('a=ssrc')) continue;
    out.push(isDirection(line) ? 'a=inactive' : line);
  }
  return text(out);
}

/**
 * A section of Teams' that libwebrtc takes no media on (its data channel, a
 * refused one), refused under its mid: libwebrtc then never gives a section of
 * this side's a mid Teams already uses.
 */
function reserved(section: Section, mid: string): string {
  const kind = kindOf(section);
  if (kind !== 'audio' && kind !== 'video') return text(['m=application 0 UDP/DTLS/SCTP webrtc-datachannel', 'c=IN IP4 0.0.0.0', `a=mid:${mid}`]);
  const codecs = section.slice(1).filter((l) => l.startsWith('a=rtpmap:') || l.startsWith('a=fmtp:'));
  return text([`m=${kind} 0 UDP/TLS/RTP/SAVPF ${formats(section)}`, 'c=IN IP4 0.0.0.0', ...codecs, `a=mid:${mid}`, 'a=inactive']);
}

const TRANSPORT = ['a=setup:', 'a=ice-ufrag:', 'a=ice-pwd:', 'a=fingerprint:', 'a=ice-options:'];

/** libwebrtc's data channel section in Teams' dialect, under `mid`. The source range it names is made up: no RTP goes on it. */
function teamsData(section: Section, mid: string, [port, address]: [string, string]): string {
  const out = [`m=x-data ${port} RTP/SAVP 127`, `c=IN IP4 ${address}`, 'a=x-data-protocol:sctp'];
  let hash = 2_166_136_261;
  for (const byte of new TextEncoder().encode(after(section, 'a=ice-ufrag:') ?? mid)) hash = Math.imul(hash ^ byte, 16_777_619) >>> 0;
  const source = (hash | 1) >>> 0;
  out.push(`a=x-ssrc-range:${source}-${source}`, 'a=rtpmap:127 x-data/90000');
  for (const line of section.slice(1)) {
    if (TRANSPORT.some((p) => line.startsWith(p))) out.push(line);
    else {
      const candidate = candidateFields(line);
      if (candidate?.udp) out.push(`a=candidate:${candidate.plain}`);
    }
  }
  out.push(`a=mid:${mid}`, 'a=sendrecv', 'a=rtcp-mux', 'a=label:data');
  return text(out);
}

/** Teams' data section as libwebrtc's SCTP data channel, under `mid`. */
function plainData(section: Section, mid: string): string {
  const out = [`m=application ${field(section, 1)} UDP/DTLS/SCTP webrtc-datachannel`];
  for (const line of section.slice(1)) {
    if (line.startsWith('c=') || TRANSPORT.some((p) => line.startsWith(p))) out.push(line);
    else if (line.startsWith('a=candidate:')) {
      const fields = line.slice('a=candidate:'.length).split(' ');
      if (fields[2]?.toLowerCase() !== 'udp') continue;
      const end = fields.indexOf('MTURNID');
      out.push(`a=candidate:${(end < 0 ? fields : fields.slice(0, end)).join(' ')}`);
    }
  }
  out.push(`a=mid:${mid}`, 'a=sctp-port:5000', 'a=max-message-size:262144');
  return text(out);
}

/** Teams' session lines in plain WebRTC, bundling `mids`. */
function plainHead(head: readonly string[], mids: readonly string[]): string {
  const out: string[] = [];
  for (const line of head) {
    if (line.startsWith('a=group:') || line.startsWith('a=x-')) continue;
    out.push(line);
    if (line.startsWith('t=')) out.push(`a=group:BUNDLE ${mids.join(' ')}`);
  }
  return text(out);
}

/** A local SDP's session lines for Teams, bundling `mids`. */
function teamsHead(head: readonly string[], mids: readonly string[]): string {
  return text(head.map((line) => (line.startsWith('a=group:BUNDLE') ? `a=group:BUNDLE ${mids.join(' ')}` : line)));
}

/**
 * This side's plain offer in Teams' dialect: its audio, the camera section and the
 * screen section, a section of this side's own taking the label over from one
 * that only received. A 1:1 call's offer keeps Teams' slots in their order (audio,
 * camera, screen, data), as its web client's do: a slot the call has but whose
 * section is refused now goes as a placeholder (`m=video 0 RTP/SAVP 34` with its
 * label, `m=x-data 0`), since Teams refuses an offer that drops one
 * (`mediaNegotiationFailure`). The offer waits in `layout` for Teams' answer (`plainAnswer`).
 */
export function teamsOffer(local: string, sending: Sending, layout: Layout): string {
  const sdp = capped(local);
  const [head, sections] = split(sdp);
  const address = mediaAddress(sdp);
  const labelled = (s: Section): Label | null => {
    const mid = midOf(s);
    return own(s) ?? (mid === null ? undefined : layout.labels.get(mid)) ?? null;
  };
  let spareScreen = -1;
  if (layout.group && !sections.some((s) => isOpen(s) && labelled(s) === 'screen')) {
    spareScreen = sections.findLastIndex((s) => isOpen(s) && kindOf(s) === 'video' && labelled(s) === null);
  }
  const kept: [number, Label | null][] = [];
  const closed: (Label | null)[] = [];
  let audio = false;
  sections.forEach((section, at) => {
    if (!isOpen(section)) {
      const mid = midOf(section);
      const label = mid === null ? undefined : layout.labels.get(mid);
      if (kindOf(section) === 'application') closed.push(null);
      else if (kindOf(section) === 'video' && label !== undefined) closed.push(label);
      return;
    }
    let label: Label;
    if (kindOf(section) === 'audio' && !audio) {
      audio = true;
      label = 'audio';
    } else if (kindOf(section) === 'video') label = at === spareScreen ? 'screen' : labelled(section) ?? 'camera';
    else if (kindOf(section) === 'application' && !kept.some(([, l]) => l === null)) {
      kept.push([at, null]);
      return;
    } else return;
    const i = kept.findIndex(([, l]) => l === label);
    if (i >= 0 && layout.group && label === 'camera') kept.push([at, label]);
    else if (i >= 0 && own(section) !== null) kept[i] = [at, label];
    else if (i < 0) kept.push([at, label]);
  });
  const mids: string[] = [];
  let body = '';
  if (layout.group) {
    layout.described = kept.flatMap(([at, label]): [string, Label | null][] => {
      const section = sections[at]!;
      const mid = midOf(section);
      if ((label !== 'camera' && label !== 'screen') || directionOf(section) === 'recvonly' || mid === null) return [];
      return [[mid, own(section)]];
    });
  }
  const slots: [number, string][] = [];
  for (const [at, label] of kept) {
    const section = sections[at]!;
    const mid = midOf(section);
    if (mid === null) continue;
    mids.push(mid);
    if (label === null) {
      slots.push([slotOf(null), teamsData(section, mid, address)]);
      continue;
    }
    if (label !== 'audio') layout.labels.set(mid, label);
    slots.push([slotOf(label), teamsSection(section, label, mid, address, toldDirection(section, sending, layout.group))]);
  }
  if (!layout.group) {
    for (const label of closed) {
      if (!slots.some(([rank]) => rank === slotOf(label))) slots.push([slotOf(label), placeholder(label)]);
    }
    slots.sort(([a], [b]) => a - b);
  }
  layout.offered = sdp;
  return teamsHead(head, mids) + slots.map(([, text]) => text).join('');
}

/** Where a section goes in a 1:1 offer, in Teams' order; null is the data's. */
function slotOf(label: Label | null): number {
  return label === 'audio' ? 0 : label === 'camera' ? 1 : label === 'screen' ? 2 : 3;
}

/** A slot with no section now, as Teams' web client offers it: no mid, port 0. */
function placeholder(label: Label | null): string {
  return label === null ? 'm=x-data 0 RTP/SAVP 127\r\na=label:data\r\n' : `m=video 0 RTP/SAVP 34\r\na=label:${LABELS[label]}\r\n`;
}

/**
 * Teams' answer to this side's offer waiting in `layout`, in plain WebRTC: a
 * section for each of the offer's, refused where Teams' answer has none. Null
 * with no offer waiting, or no audio answered.
 */
export function plainAnswer(sdp: string, layout: Layout): string | null {
  const offer = layout.offered;
  if (offer === null) return null;
  layout.offered = null;
  const [head, answered] = split(sdp);
  const [, offered] = split(offer);
  for (const section of answered) {
    const mid = midOf(section);
    const id = streamIdOf(section);
    if (mid !== null && id !== null) layout.streams.set(mid, id);
  }
  let body = '';
  const bundle: string[] = [];
  let audio = false;
  for (const section of offered) {
    const mid = midOf(section) ?? '';
    const kind = kindOf(section);
    const usable = (a: Section) => isOpen(a) && isOpen(section);
    if (kind === 'application') {
      const data = answered.find((a) => usable(a) && kindOf(a) === 'x-data' && midOf(a) === mid);
      if (data === undefined) body += closed(section);
      else {
        body += plainData(data, mid);
        bundle.push(mid);
      }
      continue;
    }
    let answer = answered.filter((a) => usable(a) && kindOf(a) === kind).find((a) => midOf(a) === mid)
      ?? answered.find((a) => usable(a) && kindOf(a) === 'audio' && kind === 'audio') ?? null;
    if (kind === 'audio' && audio) answer = null;
    if (answer !== null && (kindOf(answer) === 'audio' || kindOf(answer) === 'video')) {
      audio ||= kindOf(answer) === 'audio';
      const stream = kindOf(answer) === 'video' && sends(directionOf(answer)) ? remoteStream(mid) : null;
      body += plainSection(answer, mid, stream, () => true);
      bundle.push(mid);
    } else body += closed(section);
  }
  if (!audio) return null;
  const plain = plainHead(head, bundle) + body;
  layout.remote = plain;
  return plain;
}

/** Where a video section of Teams' goes among the call's, and under which mid:
 *  its own, or that with a `v` for each section of another kind already there. */
function videoPlace(slots: Section[], theirs: string): [number | null, string] {
  for (let mid = theirs; ; mid += 'v') {
    const at = slots.findIndex((s) => midOf(s) === mid);
    if (at < 0) return [null, mid];
    if (kindOf(slots[at]!) === 'video') return [at, mid];
  }
}

/**
 * An offer of Teams' in plain WebRTC, made to fit the call's sections: each the
 * call has keeps its place, the audio its mid whatever Teams numbers it, a video
 * section under a new mid comes after them, and one Teams no longer lists is
 * refused. libwebrtc also refuses an extension id given another URI (Teams' hold
 * offer moves id 3 from transport-wide-cc to its own feedback extension): such an
 * extension is left out, so the answer declines it. Null without audio.
 */
export function plainOffer(sdp: string, layout: Layout): string | null {
  const previous = layout.remote;
  layout.remote = '';
  const [, slots] = split(previous);
  const active = extensions(previous);
  const keep = (line: string) => {
    const own = extension(line);
    return own === null || !active.some((other) => (other.id === own.id) !== (other.uri === own.uri));
  };
  const [head, sections] = split(sdp);
  const out: [string, string, boolean][] = slots.map((s) => [midOf(s) ?? '', closed(s), false]);
  const audioSlot = slots.findIndex((s) => kindOf(s) === 'audio');
  let audio = false;
  const dataSlot = slots.findIndex((s) => kindOf(s) === 'application' && isOpen(s));
  layout.mids.clear();
  layout.folded.clear();
  for (const section of sections) {
    const theirs = midOf(section);
    if (theirs === null) continue;
    if (isOpen(section) && kindOf(section) === 'x-data') {
      const mid = dataSlot >= 0 ? out[dataSlot]![0] : theirs;
      layout.mids.set(theirs, mid);
      const id = streamIdOf(section);
      if (id !== null) layout.streams.set(mid, id);
      const at = dataSlot >= 0 ? dataSlot : out.findIndex(([m]) => m === mid);
      if (at >= 0) out[at] = [mid, plainData(section, mid), true];
      else out.push([mid, plainData(section, mid), true]);
      continue;
    }
    const folded = kindOf(section) === 'video' && isOpen(section) ? foldedOf(section) : null;
    if (folded !== null) {
      const [count, line] = folded;
      const label = labelIn(section) ?? 'camera';
      const ids = streamIdsOf(section);
      const plains: string[] = [];
      for (let at = 0; at < count; at += 1) {
        const wanted = at === 0 ? theirs : `${theirs}x${at}`;
        const [slot, mid] = videoPlace(slots, wanted);
        layout.labels.set(mid, label);
        const id = ids.length === count ? ids[at] : at + 1 === count ? ids.at(-1) : undefined;
        if (id !== undefined) layout.streams.set(mid, id);
        const stream = sends(directionOf(section)) ? remoteStream(mid) : null;
        const plain = plainSection(section, mid, stream, keep);
        if (slot !== null) out[slot] = [mid, plain, true];
        else out.push([mid, plain, true]);
        plains.push(mid);
      }
      layout.mids.set(theirs, plains[0]!);
      layout.folded.set(theirs, [line, plains]);
      continue;
    }
    if (!isOpen(section) || (kindOf(section) !== 'audio' && kindOf(section) !== 'video')) {
      if (!out.some(([mid]) => mid === theirs)) out.push([theirs, reserved(section, theirs), false]);
      continue;
    }
    let slot: number | null;
    let mid: string;
    let label: Label;
    if (kindOf(section) === 'audio' && !audio) {
      audio = true;
      label = 'audio';
      [slot, mid] = audioSlot >= 0 ? [audioSlot, out[audioSlot]![0]] : [null, theirs];
    } else if (kindOf(section) === 'video') {
      label = labelIn(section) ?? 'camera';
      [slot, mid] = videoPlace(slots, theirs);
    } else continue;
    layout.mids.set(theirs, mid);
    if (label !== 'audio') layout.labels.set(mid, label);
    const id = streamIdOf(section);
    if (id !== null) layout.streams.set(mid, id);
    const stream = kindOf(section) === 'video' && sends(directionOf(section)) ? remoteStream(mid) : null;
    const plain = plainSection(section, mid, stream, keep);
    if (slot !== null) out[slot] = [mid, plain, true];
    else out.push([mid, plain, true]);
  }
  if (!audio) return null;
  const bundle = out.filter(([, , open]) => open).map(([mid]) => mid);
  const plain = plainHead(head, bundle) + out.map(([, section]) => section).join('');
  layout.remote = plain;
  layout.offered = null;
  return plain;
}

/**
 * A local answer to Teams' `offer` (made plain by `plainOffer`) in Teams' dialect:
 * the offer's sections in its order under its mids, each with no plain answer
 * refused with port 0, as its own client does.
 */
export function teamsAnswer(local: string, offer: string, sending: Sending, layout: Layout): string {
  const answer = capped(local);
  const [head, answered] = split(answer);
  const address = mediaAddress(answer);
  const [, offered] = split(offer);
  let body = '';
  const bundle: string[] = [];
  for (const section of offered) {
    const theirs = midOf(section) ?? '';
    const folded = layout.folded.get(theirs);
    const first = folded?.[1].map((mid) => answered.find((a) => isOpen(a) && midOf(a) === mid)).find((a) => a !== undefined);
    if (folded !== undefined && first !== undefined) {
      const label = layout.labels.get(folded[1][0]!) ?? 'camera';
      bundle.push(theirs);
      for (const line of sdpLines(teamsSection(first, label, theirs, address, toldDirection(first, sending, layout.group)))) {
        if (line.startsWith('a=x-ssrc-range') || line.startsWith('a=ssrc')) continue;
        body += `${line}\r\n`;
        if (line.startsWith('a=label:')) body += `${folded[0]}\r\n`;
      }
      continue;
    }
    const plain = layout.mids.get(theirs);
    const found = plain === undefined ? undefined : answered.find((a) => isOpen(a) && midOf(a) === plain);
    if (found !== undefined && kindOf(found) === 'application') {
      bundle.push(theirs);
      body += teamsData(found, theirs, address);
    } else if (found !== undefined) {
      const label: Label = kindOf(found) === 'audio' ? 'audio' : (plain === undefined ? undefined : layout.labels.get(plain)) ?? 'camera';
      bundle.push(theirs);
      body += teamsSection(found, label, theirs, address, toldDirection(found, sending, layout.group));
    } else {
      const [kind = '', , ...rest] = section[0]!.split(' ');
      body += `${kind} 0 ${rest.join(' ')}\r\n`;
      if (midOf(section) !== null) body += `a=mid:${theirs}\r\n`;
    }
  }
  return teamsHead(head, bundle) + body;
}

/** The videos the other side sends now: each section's stream id on this side and what it carries. */
export function remoteVideos(layout: Layout): [string, Label][] {
  const out: [string, Label][] = [];
  for (const section of split(layout.remote)[1]) {
    if (kindOf(section) !== 'video' || !isOpen(section)) continue;
    const stream = streamOf(section);
    const mid = midOf(section);
    if (stream !== null && mid !== null) out.push([stream, layout.labels.get(mid) ?? 'camera']);
  }
  return out;
}

/** The video sections Teams sends on, with the stream id it gave each. */
export function videoSlots(layout: Layout): VideoSlot[] {
  return split(layout.remote)[1].flatMap((s) => {
    if (kindOf(s) !== 'video' || !isOpen(s)) return [];
    const [stream, mid] = [streamOf(s), midOf(s)];
    const streamId = mid === null ? undefined : layout.streams.get(mid);
    if (stream === null || mid === null || streamId === undefined) return [];
    return [{ streamId, stream, label: layout.labels.get(mid) ?? 'camera', mid: teamsMid(layout, mid) }];
  });
}

function teamsMid(layout: Layout, plain: string): string {
  for (const [theirs, [, mids]] of layout.folded) if (mids.includes(plain)) return theirs;
  for (const [theirs, mid] of layout.mids) if (mid === plain) return theirs;
  return plain;
}

/** Whether an offer puts the call on hold: nothing goes either way any more. */
export function onHold(sdp: string): boolean {
  const media = split(sdp)[1].filter((s) => isOpen(s) && ['audio', 'video'].includes(kindOf(s)));
  return media.length > 0 && media.every((s) => directionOf(s) === 'inactive');
}

export function fromMediaServer(sdp: string): boolean {
  return split(sdp)[1].some((s) => kindOf(s) === 'x-data' && isOpen(s) && streamIdOf(s) !== null);
}

/** The stream id Teams gave the data channel's section: this side's address on it. */
export function dataStream(layout: Layout): number | null {
  const section = split(layout.remote)[1].find((s) => kindOf(s) === 'application' && isOpen(s));
  const mid = section === undefined ? null : midOf(section);
  return (mid === null ? undefined : layout.streams.get(mid)) ?? null;
}

/** The call's modalities as Teams' requests name them. */
export function modalities(layout: Layout, sending: Sending): string[] {
  const remote = remoteVideos(layout);
  const out = ['Audio'];
  if (sending.camera || remote.some(([, l]) => l === 'camera')) out.push('Video');
  if (sending.screen) out.push('ScreenSharer');
  else if (remote.some(([, l]) => l === 'screen')) out.push('ScreenViewer');
  return out;
}

/**
 * A group call's sections that may send and what each does now, as
 * `updateMediaDescriptions` lists them: this side's camera `sendrecv`, its
 * screen `sendonly`, each with its label; every other one `recvonly`.
 */
export function mediaDescriptions(layout: Layout, sending: Sending): Doc[] {
  return layout.described.map(([mid, mine]) => {
    if (mine === 'camera' && sending.camera) return { mid, direction: 'sendrecv', label: LABELS.camera };
    if (mine === 'screen' && sending.screen) return { mid, direction: 'sendonly', label: LABELS.screen };
    return { mid, direction: 'recvonly' };
  });
}

/** The mid of this side's own camera or screen section in a group call. */
export function ownMid(layout: Layout, label: Label): string | null {
  return layout.described.find(([, mine]) => mine === label)?.[0] ?? null;
}

/** The stream id the media server gave this side's own camera or screen section. */
export function ownStream(layout: Layout, label: Label): number | null {
  const mid = ownMid(layout, label);
  return (mid === null ? undefined : layout.streams.get(mid)) ?? null;
}

/** From what Teams was told to what is sent now, one change at a time, each with what it changed: the camera's first. */
export function sendingSteps(told: Sending, now: Sending): [Sending, Label][] {
  const steps: [Sending, Label][] = [];
  let at = told;
  if (at.camera !== now.camera) {
    at = { ...at, camera: now.camera };
    steps.push([at, 'camera']);
  }
  if (at.screen !== now.screen) {
    at = { ...at, screen: now.screen };
    steps.push([at, 'screen']);
  }
  return steps;
}

/**
 * `present`: in the call, an endpoint of its own there, not only waiting in the lobby, and not told gone (`state: inactive`).
 * `sources`: the cameras and screens its endpoints have, sending or not (a group call's). `version`: its entry's own, one older than the last taken being stale.
 */
export type RosterChange = {
  mri: string; name: string; present: boolean; detailsOnly?: boolean; audioHeld?: boolean; sources: Source[]; version: number | null;
  muted: boolean;
  /** Muted by someone else, which only the service lifts (`askUnmuteBody`). */
  serverMuted: boolean;
  /** The endpoints it is in the call with. */
  endpoints: string[];
};
export type LegLinks = { callLeg: string | null; renegotiation: string | null; mediaDescriptions: string | null; channelParameters: string | null; videoControl: string | null; hold: string | null; transfer: string | null };
export type CallPushEvent =
  | { kind: 'progress'; status: 'ringing' | 'forwarded' | 'voicemail' }
  /**
   * The other side's SDP: the call taken (`callAcceptance`, which may leave out an SDP that came early), or with
   * `early` a `mediaAnswer`, which answers this side's new offer, or before the acceptance is what a ringing client
   * prepares, no pick-up.
   */
  | { kind: 'accepted'; sdp: string | null; sdpType: string | null; early: boolean; acknowledge: string | null; links: LegLinks; keepAliveSeconds: number | null; lobby: boolean }
  /** `rejection`: where an offer this side cannot answer is refused (`negotiationFailureBody`). */
  | { kind: 'negotiation'; sdp: string; sdpType: string | null; answerLink: string; rejection: string | null; mediaLeg: string | null; links: LegLinks; fresh: boolean; escalation: boolean }
  | { kind: 'ended'; end: CallEnd }
  /** Another call takes this one's place (`call/replacement`): someone merged it into theirs. Answered at once, without ringing. */
  | { kind: 'replaced'; answer: TeamsAnswering }
  /** The other side hands this call to someone else (`call/transfer`): this side is to call them itself. */
  | { kind: 'transferred'; transfer: Transfer }
  /** Someone this call rang will not come (`addParticipantFailure`). */
  | { kind: 'notComing' }
  | { kind: 'roster'; changes: RosterChange[]; sequence: number | null; full: boolean }
  /** Teams refused this side's last offer (`call/rejection`, `mediaNegotiationFailure`): the call goes on as negotiated before. */
  /** `crossed`: another negotiation was running, the offer worth sending again. */
  | { kind: 'rejected'; reason: string; crossed: boolean }
  | { kind: 'relinked'; links: LegLinks }
  /** What the media server takes of this side's videos, by the stream id it gave each; a push can come twice, or after a newer one. */
  | { kind: 'wishes'; sequence: number | null; wishes: [number, ScreenWish][] }
  | { kind: 'retargeted'; ok: boolean; playback?: boolean }
  | { kind: 'other' };

/** A transfer's `transferor` goes back as it came: the service's authorization is in it. */
export type Transfer = { target: string; transferor: unknown; context: unknown; acceptance: string | null; completion: string | null };

export type TeamsOffer = { sdp: string; sdpType: string | null; mediaLeg: string | null };

/** What answers a ringing call (`callNotification` of its push): its offer, unless its `attach` hands it, and this account's participant in it. */
export type TeamsAnswering = { attach: string; offer: TeamsOffer | null; participant: string | null; conversation: string };

/** The SDP dialect this client offers first; an answer or a new offer keeps the one the other side's last offer named, or the call controller ends the call. */
export const SDP_TYPE = 'application/sdp-ngc-1.0';

export function sdpTypeOf(content: Doc | null | undefined): string | null {
  const named = content?.contentType;
  return typeof named === 'string' && named.startsWith('application/sdp-ngc-') ? named : null;
}

/** A `mediaContent`'s offer. */
export function offerIn(content: unknown): TeamsOffer | null {
  if (typeof content !== 'object' || content === null) return null;
  const sdp = textOf(content as Doc, 'blob');
  return sdp === null ? null : { sdp, sdpType: sdpTypeOf(content as Doc), mediaLeg: textOf(content as Doc, 'mediaLegId') };
}

/** What a ring's `gp`, or a replacement's body, says of answering it; null when it cannot be here. */
export function answeringOf(body: Doc | null): TeamsAnswering | null {
  const call = body?.callNotification as Doc | undefined;
  const attach = httpsOf((call?.links as Doc | undefined)?.attach);
  const conversation = httpsOf((body?.conversationInvitation as Doc | undefined)?.conversationController);
  if (attach === null || conversation === null) return null;
  const participant = textOf(call?.to as Doc | undefined, 'participantId') ?? textOf(body?.debugContent as Doc | undefined, 'participantId');
  return { attach, offer: offerIn(call?.mediaContent), participant, conversation };
}

export class RosterOrder {
  private sequence: number | null = null;
  private readonly versions = new Map<string, number>();

  take(changes: readonly RosterChange[], sequence: number | null): RosterChange[] | null {
    if (sequence !== null) {
      if (this.sequence !== null && sequence <= this.sequence) return null;
      this.sequence = sequence;
    }
    return changes.filter((change) => {
      if (change.version === null) return true;
      const key = change.mri.toLowerCase();
      const last = this.versions.get(key) ?? 0;
      this.versions.set(key, Math.max(last, change.version));
      return change.version >= last;
    });
  }
}

function numberOf(v: unknown): number | null {
  if (typeof v === 'number' && Number.isSafeInteger(v) && v >= 0) return v;
  if (typeof v === 'string' && /^\d+$/.test(v)) return Number(v);
  return null;
}

const inCall = (endpoint: unknown) => {
  const e = endpoint as Doc | null;
  return e?.call !== undefined || e?.lobby === undefined;
};

/** A link of Teams' calling service: https on its own hosts only, since the Skype token goes with it. */
export function callingUrl(raw: string): boolean {
  try {
    const url = new URL(raw);
    const host = url.hostname;
    return url.protocol === 'https:' && url.username === '' && (host.endsWith('.teams.microsoft.com') || host.endsWith('.skype.com'));
  } catch {
    return false;
  }
}

const httpsOf = (v: unknown) => (typeof v === 'string' && v.startsWith('https://') ? v : null);

export const NO_LINKS: LegLinks = { callLeg: null, renegotiation: null, mediaDescriptions: null, channelParameters: null, videoControl: null, hold: null, transfer: null };

const controlLink = (url: string | null) => url && callingUrl(url) ? url : null;

/** The links beside a document's content, or in the acknowledgement it answers with. */
export function legLinksOf(doc: Doc): LegLinks {
  const beside = doc.links as Doc | undefined;
  const acknowledged = (doc.callAcceptanceAcknowledgement as Doc | undefined)?.links as Doc | undefined;
  const link = (name: string) => httpsOf(beside?.[name]) ?? httpsOf(acknowledged?.[name]);
  return {
    callLeg: link('callLeg'), renegotiation: link('mediaRenegotiation'), mediaDescriptions: link('updateMediaDescriptions'),
    channelParameters: link('applyChannelParameters'), videoControl: link('controlVideoStreaming'),
    hold: controlLink(link('hold')), transfer: controlLink(link('transfer')),
  };
}

/** `held` with the links `newer` names, keeping those it does not. */
export function takeLinks(held: LegLinks, newer: LegLinks): LegLinks {
  return {
    callLeg: newer.callLeg ?? held.callLeg, renegotiation: newer.renegotiation ?? held.renegotiation, mediaDescriptions: newer.mediaDescriptions ?? held.mediaDescriptions,
    channelParameters: newer.channelParameters ?? held.channelParameters, videoControl: newer.videoControl ?? held.videoControl,
    hold: newer.hold ?? held.hold, transfer: newer.transfer ?? held.transfer,
  };
}

const pushedLinks = (body: Doc, content: Doc) => takeLinks(legLinksOf(content), legLinksOf(body));

/** Where this side's own new offers go: the link a pushed acceptance names, or the one the acceptance of a call answered here comes back with. */
export function renegotiationLink(answer: Doc): string | null {
  return legLinksOf(answer).renegotiation;
}

export function isCallCallback(envelope: Doc, endpoint: string): boolean {
  return typeof envelope.url === 'string' && envelope.url.includes(`callAgent/${endpoint}/`);
}

/** An endpoint's videos, from its `call.mediaStreams`. */
function sourcesOf(endpoint: unknown): Source[] {
  const streams = ((endpoint as Doc | null)?.call as Doc | undefined)?.mediaStreams;
  if (!Array.isArray(streams)) return [];
  return streams.flatMap((stream: Doc) => {
    const label = stream?.label;
    if (label !== 'main-video' && label !== 'applicationsharing-video') return [];
    const id = stream.sourceId;
    if (typeof id !== 'number' || !Number.isSafeInteger(id)) return [];
    return [{ id, screen: label === 'applicationsharing-video', live: stream.direction === 'sendrecv' || stream.direction === 'sendonly' }];
  });
}

const audioOf = (endpoint: unknown): Doc[] => {
  const streams = ((endpoint as Doc | null)?.call as Doc | undefined)?.mediaStreams;
  return Array.isArray(streams) ? streams.filter((stream: Doc) => stream?.type === 'audio') : [];
};
function audioHeld(live: [string, unknown][]): boolean | undefined {
  const devices = live.map(([, endpoint]) => audioOf(endpoint));
  if (devices.some((streams) => streams.some(({ direction }) => direction === 'sendrecv' || direction === 'sendonly' || direction === 'recvonly'))) return false;
  if (devices.length && devices.every((streams) => streams.length && streams.every(({ direction }) => direction === 'inactive'))) return true;
  return undefined;
}

const serverMuted = (endpoint: unknown) => {
  const audio = audioOf(endpoint);
  return audio.length > 0 && audio.every((stream) => stream.serverMuted === true);
};
const mutedAt = (endpoint: unknown) =>
  serverMuted(endpoint) || (((endpoint as Doc | null)?.endpointState as Doc | undefined)?.state as Doc | undefined)?.isMuted === true;

/** The end of a call this account took over on another device (its "Transfer to this device"). */
const MOVED = 5027;
/** Another negotiation was running (`NegotiationIsInProgress`). */
const CROSSED = 491;

export function callPushEvent(envelope: Doc): CallPushEvent {
  const body = pushedBody(envelope);
  if (body === null) return { kind: 'other' };
  const url = typeof envelope.url === 'string' ? envelope.url : '';
  const doc = (v: unknown) => (typeof v === 'object' && v !== null && !Array.isArray(v) ? v as Doc : null);
  const progress = doc(body.callProgress);
  if (progress?.status === 'ringing') return { kind: 'progress', status: 'ringing' };
  if (progress?.status === 'forwarded') return { kind: 'progress', status: textOf(progress, 'forwardingDestinationType')?.toLowerCase() === 'voicemail' ? 'voicemail' : 'forwarded' };
  if (url.includes('/call/replacement')) {
    const answer = answeringOf(body);
    return answer === null ? { kind: 'other' } : { kind: 'replaced', answer };
  }
  const transfer = doc(body.callTransfer);
  if (transfer !== null) {
    const target = textOf(doc(transfer.target), 'id');
    if (target === null) return { kind: 'other' };
    const links = doc(transfer.links);
    return { kind: 'transferred', transfer: { target, transferor: transfer.transferor ?? null, context: transfer.transferContext ?? null, acceptance: httpsOf(links?.transferAcceptance), completion: httpsOf(links?.transferCompletion) } };
  }
  const control = doc(body.controlVideoStreaming);
  if (control !== null) return { kind: 'wishes', sequence: numberOf(control.sequenceNumber), wishes: wishesOf(control) };
  const picked = doc(body.callAcceptance);
  const accepted = picked ?? doc(body.mediaAnswer);
  if (accepted !== null) {
    const content = doc(accepted.mediaContent);
    const sdp = textOf(content, 'blob');
    if (sdp !== null || picked !== null) {
      const links = doc(accepted.links);
      return {
        kind: 'accepted', sdp, sdpType: sdpTypeOf(content), early: picked === null,
        acknowledge: textOf(links, 'acknowledgement') ?? textOf(links, 'mediaAcknowledgement'), links: pushedLinks(body, accepted),
        keepAliveSeconds: typeof accepted.callKeepAliveInterval === 'number' ? accepted.callKeepAliveInterval : null,
        lobby: accepted.controllerName === 'lobby' || body.controllerName === 'lobby',
      };
    }
  }
  const negotiation = doc(body.mediaNegotiation);
  const offered = offerIn(negotiation?.mediaContent);
  const answerLink = textOf(doc(negotiation?.links), 'mediaAnswer');
  if (negotiation !== null && offered !== null && answerLink !== null) {
    const flag = (key: string) => doc(negotiation.mediaContent)?.[key] === true || negotiation[key] === true;
    return { kind: 'negotiation', ...offered, answerLink, rejection: httpsOf(doc(negotiation.links)?.rejection), links: pushedLinks(body, negotiation), fresh: flag('newOffer'), escalation: flag('escalationOccurring') };
  }
  if (typeof envelope.url === 'string' && envelope.url.includes('/rosterUpdate')
    && typeof body.participants === 'object' && body.participants !== null) {
    const changes = Object.entries(body.participants as Record<string, Doc>).map(([mri, entry]) => {
      const name = (entry.details as Doc | undefined)?.displayName;
      const endpoints = entry.endpoints;
      const object = typeof endpoints === 'object' && endpoints !== null && !Array.isArray(endpoints) ? (endpoints as Record<string, unknown>) : null;
      const gone = 'state' in entry && (entry.state === null || entry.state === 'inactive');
      const live = object === null || gone ? [] : Object.entries(object).filter(([, endpoint]) => inCall(endpoint));
      const held = audioHeld(live);
      const all = (is: (endpoint: unknown) => boolean) => live.length > 0 && live.every(([, endpoint]) => is(endpoint));
      return {
        mri,
        name: typeof name === 'string' ? name : '',
        present: live.length > 0,
        ...(held === undefined ? {} : { audioHeld: held }),
        ...(!gone && endpoints === undefined ? { detailsOnly: true } : {}),
        sources: live.flatMap(([, endpoint]) => sourcesOf(endpoint)),
        version: numberOf(entry.version),
        muted: all(mutedAt),
        serverMuted: all(serverMuted),
        endpoints: live.map(([id]) => id),
      };
    });
    return { kind: 'roster', changes, sequence: numberOf(body.sequenceNumber), full: body.type === 'MultiPartyEndpoint' };
  }
  if (typeof body.mediaAcknowledgement === 'object' && body.mediaAcknowledgement !== null) return { kind: 'relinked', links: pushedLinks(body, body.mediaAcknowledgement as Doc) };
  const retarget = (body.retargetCompletion ?? body.retargetCompleted ?? (typeof envelope.url === 'string' && envelope.url.includes('/retargetCompletion') ? body : undefined)) as Doc | undefined;
  if (retarget !== undefined) {
    const result = doc(retarget.retargetCompleted) ?? retarget;
    const ok = result.code === 0;
    return { kind: 'retargeted', ok, ...(ok && result.audioBotType === 'audioPlayback' ? { playback: true } : {}) };
  }
  const failure = doc(body.mediaNegotiationFailure);
  if (failure !== null) {
    const clip = (v: unknown) => (JSON.stringify(v) ?? '').slice(0, 600);
    return { kind: 'rejected', reason: `${clip(failure)} ${clip(body.debugContent ?? '')}`, crossed: failure.code === CROSSED };
  }
  if (url.includes('/addParticipantFailure')) return { kind: 'notComing' };
  // Both ends' callbacks may carry the end itself, not under its name.
  const over = url.includes('/conversationEnd') || url.includes('/call/end');
  const end = body.callEnd ?? body.conversationEnd ?? body.sessionRejection ?? (over ? body : undefined);
  if (end !== undefined) {
    const number = (key: string) => [doc(end)?.[key], body[key]].find((v) => typeof v === 'number') as number | undefined ?? 0;
    const phrase = doc(end)?.phrase;
    return { kind: 'ended', end: { code: number('code'), subCode: number('subCode'), phrase: typeof phrase === 'string' ? phrase : null } };
  }
  return { kind: 'other' };
}

/** How Teams says a call ended: its codes (0 when it gives none) and wording. */
export type CallEnd = { code: number; subCode: number; phrase: string | null };

/**
 * The reason the window words, which depends on whether the call was `answered`;
 * one this client does not know keeps its codes (`teams_end:799/12`). Mirrors
 * `End::reason` in `crates/rv-teams/src/calling.rs`.
 */
export function endReason({ code, subCode, phrase }: CallEnd, answered: boolean): string {
  const orEnded = (before: string) => (answered ? 'remote_ended' : before);
  if (subCode === MOVED) return 'duplicate_identity';
  if (subCode === 10603 || code === 603) return orEnded('declined');
  if (subCode === 10056) return 'teams_signalling';
  if (subCode === 10408 || subCode === 10486 || code === 408) return answered ? 'timed_out' : 'no_answer';
  if (code >= 500 && code < 600) return 'teams_signalling';
  switch (code) {
    case 0: return 'remote_ended';
    case 403: return answered ? 'removed' : 'not_allowed';
    case 404: return orEnded('not_found');
    case 406: case 410: case 1000: return 'media_refused';
    case 430: return 'teams_signalling';
    case 450: return 'answered_elsewhere';
    case 480: return orEnded('unavailable');
    case 486: return orEnded('busy');
    case 487: return phrase?.toLowerCase().includes('another fork') ? 'answered_elsewhere' : orEnded('cancelled');
    default: return `teams_end:${code}/${subCode}`;
  }
}

export type Caller = {
  mri: string; name: string; endpoint: string; participant: string; surl: string; random: string;
  /** The dialect the other side's last SDP named; this client's own (`SDP_TYPE`) until one did. */
  sdpType?: string;
};

export const callback = (c: Caller, path: string) => `${c.surl}callAgent/${c.endpoint}/${c.random}/${path}`;
const fromOf = (c: Caller) => ({ id: c.mri, displayName: c.name, endpointId: c.endpoint, participantId: c.participant, languageId: 'en-us' });

export const holdBody = (c: Caller): Doc => ({
  hold: { holdType: 'musicOnHold', links: { holdCompletion: callback(c, 'call/holdCompletion/') } },
});

export const resumeBody = (c: Caller): Doc => ({
  resume: { links: { resumeCompletion: callback(c, 'call/resumeCompletion/') } },
});

export function resumeLink(reply: Doc): string | null {
  const links = (reply.holdResponse as Doc | undefined)?.links as Doc | undefined;
  return controlLink(httpsOf(links?.resume));
}

export const ringingBody = (c: Caller): Doc => ({ callProgress: { sender: fromOf(c), status: 'ringing', phrase: 'ringing' } });

const conversationRequest = (c: Caller, conversationType: string | null, suppressDialout: boolean): Doc => {
  const cb = (path: string) => callback(c, path);
  return {
    conversationType, subject: null, suppressDialout,
    roster: { type: 'Delta', rosterUpdate: cb('conversation/rosterUpdate/') },
    properties: { allowConversationWithoutHost: true, enableGroupCallEventMessages: true, enableGroupCallUpgradeMessage: false, enableGroupCallMeetupGeneration: false },
    links: {
      conversationEnd: cb('conversation/conversationEnd/'),
      conversationUpdate: cb('conversation/conversationUpdate/'),
      localParticipantUpdate: cb('conversation/localParticipantUpdate/'),
      addParticipantSuccess: cb('conversation/addParticipantSuccess/'),
      addParticipantFailure: cb('conversation/addParticipantFailure/'),
      addModalitySuccess: cb('conversation/addModalitySuccess/'),
      addModalityFailure: cb('conversation/addModalityFailure/'),
      confirmUnmute: cb('conversation/confirmUnmute/'),
      receiveMessage: cb('conversation/receiveMessage/'),
    },
  };
};

const mediaController = (c: Caller): Doc => ({ controlVideoStreaming: callback(c, 'call/controlVideoStreaming/'), csrcInfo: callback(c, 'call/csrcInfo/') });

const DIRECT = ['Audio'];
const THROUGH_SERVER = ['Audio', 'ScreenViewer'];

const callInvitation = (c: Caller, offer: string, callModalities: readonly string[]): Doc => {
  const cb = (path: string) => callback(c, path);
  return {
    callModalities, replaces: null, transferor: null,
    links: { progress: cb('call/progress/'), mediaAnswer: cb('call/mediaAnswer/'), acceptance: cb('call/acceptance/'), redirection: cb('call/redirection/'), end: cb('call/end/') },
    clientContentForMediaController: mediaController(c),
    pstnContent: { emergencyCallCountry: '', platformName: CALL_CLIENT, publicApiCall: false },
    mediaContent: { blob: offer, contentType: SDP_TYPE, requiredFeatures: 'nonByPass' },
  };
};

const endpointState = (sequence: number): Doc => ({
  endpointStateSequenceNumber: sequence,
  endpointProperties: { additionalEndpointProperties: { infoShownInReportMode: 'FullInformation' } },
});

const ENDPOINT = { capabilities: null, endpointCapabilities: 73463, clientEndpointCapabilities: 114259690, endpointMetadata: { holographicCapabilities: 3 } };

/** `epconv`'s body placing a call to `to`, a group's with its `thread`. */
export function placeCallBody(c: Caller, to: readonly string[], thread: string | null, offer: string, target: string): Doc {
  return {
    conversationRequest: conversationRequest(c, null, false),
    groupContext: null,
    groupChat: thread === null ? null : { threadId: thread, messageId: null },
    participants: { from: fromOf(c), to: to.map((id) => ({ id, participantId: target })) },
    ...ENDPOINT,
    meetingInfo: null,
    endpointState: endpointState(1),
    callInvitation: callInvitation(c, offer, thread === null ? DIRECT : THROUGH_SERVER),
  };
}

/** `epconv`'s body starting a channel's call, as Teams' Meet in a channel does: it rings no one. */
export function startChannelCallBody(c: Caller, thread: string, offer: string): Doc {
  return {
    conversationRequest: conversationRequest(c, 'huddleGroupCall', true),
    groupContext: null,
    groupChat: { threadId: thread, messageId: null },
    participants: { from: fromOf(c), to: [] },
    ...ENDPOINT,
    meetingInfo: null,
    endpointState: endpointState(1),
    callInvitation: callInvitation(c, offer, THROUGH_SERVER),
  };
}

/** A meeting's call, or a channel's: its thread, the message it hangs off (`0` for the thread's own) and its organizer. */
export type MeetingJoin = { thread: string; message: string; organizer: string; tenant: string };

/**
 * The call to join in a thread, from its threads document (`threadProperties=1`):
 * the one running (`awareness_conversationLiveState:*`, `Active`), else the
 * thread's meeting (`meeting`); null when it has neither. Mirrors `meeting_join`
 * in `crates/rv-teams/src/calling.rs`.
 */
export function meetingJoin(doc: Doc, thread: string, tenant: string): MeetingJoin | null {
  const properties = threadProperties(doc);
  if (properties === null) return null;
  if (liveState(properties) !== null) return runningCall(doc, thread, tenant);
  const meeting = parsedDoc(properties.meeting);
  if (meeting === null) return null;
  const organizer = textOf(meeting, 'organizerId');
  if (organizer === null) return null;
  const link = textOf(meeting, 'meetingJoinUrl');
  return { thread, message: (link === null ? null : joinMessage(link)) ?? '0', organizer, tenant: textOf(meeting, 'tenantId') ?? tenant };
}

/**
 * The call running in a thread (`awareness_conversationLiveState:*`, `Active`),
 * from its threads document; null when none runs. A group chat's call names no
 * meeting: its initiator stands as organizer. Mirrors `running_call` in
 * `crates/rv-teams/src/calling.rs`.
 */
export function runningCall(doc: Doc, thread: string, tenant: string): MeetingJoin | null {
  const properties = threadProperties(doc);
  const live = properties === null ? null : liveState(properties);
  if (live === null) return null;
  const info = parsedDoc(live.state.meetingInfo);
  const initiator = textOf(live.state, 'groupCallInitiator');
  const organizer = textOf(info, 'organizerId') ?? (initiator?.startsWith('8:orgid:') ? initiator.slice(8) : null);
  if (organizer === null || organizer === '') return null;
  return { thread, message: textOf(live.state, 'messageId') ?? live.message ?? '0', organizer, tenant: textOf(info, 'tenantId') ?? tenant };
}

function threadProperties(doc: Doc): Doc | null {
  const properties = doc.properties ?? doc.threadProperties;
  return typeof properties === 'object' && properties !== null && !Array.isArray(properties) ? properties as Doc : null;
}

function liveState(properties: Doc, now = Date.now()): { state: Doc; message: string | null } | null {
  for (const [key, value] of Object.entries(properties)) {
    if (!key.startsWith('awareness_conversationLiveState')) continue;
    const state = parsedDoc(value);
    if (state?.status !== 'Active') continue;
    const expiration = epochMs(state.expiration);
    if (expiration !== null && expiration <= now) continue;
    const suffix = key.slice('awareness_conversationLiveState'.length);
    return { state, message: suffix.startsWith(':') && suffix.length > 1 ? suffix.slice(1) : null };
  }
  return null;
}

function epochMs(v: unknown): number | null {
  const scaled = (n: number) => (n < 100_000_000_000 ? n * 1000 : n);
  if (typeof v === 'number' && Number.isFinite(v)) return scaled(v);
  if (typeof v !== 'string') return null;
  if (/^\d+$/.test(v)) return scaled(Number(v));
  const at = Date.parse(v);
  return Number.isNaN(at) ? null : at;
}

function parsedDoc(v: unknown): Doc | null {
  if (typeof v === 'object' && v !== null && !Array.isArray(v)) return v as Doc;
  if (typeof v !== 'string') return null;
  try {
    const value: unknown = JSON.parse(v);
    return typeof value === 'object' && value !== null && !Array.isArray(value) ? value as Doc : null;
  } catch {
    return null;
  }
}

function textOf(d: Doc | null | undefined, key: string): string | null {
  const v = d?.[key];
  return typeof v === 'string' && v !== '' ? v : null;
}

/** The message a meeting link joins (`/l/meetup-join/<thread>/<message>`). */
export function joinMessage(link: string): string | null {
  let path: string[];
  try {
    path = new URL(link).pathname.split('/').filter((p) => p !== '');
  } catch {
    return null;
  }
  return path[0] === 'l' && path[1] === 'meetup-join' && (path[3] ?? '') !== '' ? path[3]! : null;
}

/** `epconv`'s body resolving a meeting's conversation, before its call is joined. */
export function joinMeetingBody(c: Caller, join: MeetingJoin): Doc {
  const { conversationType: _type, suppressDialout: _dialout, ...request } = conversationRequest(c, null, false);
  return {
    conversationRequest: request,
    groupContext: null,
    groupChat: { threadId: join.thread, messageId: join.message },
    participants: { from: fromOf(c) },
    ...ENDPOINT,
    meetingInfo: { tenantId: join.tenant, organizerId: join.organizer },
    endpointState: endpointState(0),
  };
}

/** The conversation controller's body joining the meeting's call with this offer. */
export function joinMeetingCallBody(c: Caller, join: MeetingJoin, offer: string): Doc {
  return {
    conversationRequest: conversationRequest(c, null, true),
    contentSharing: null,
    participants: { from: fromOf(c), to: [] },
    ...ENDPOINT,
    groupContext: null,
    groupChat: { threadId: join.thread, messageId: join.message },
    meetingInfo: { organizerId: join.organizer, tenantId: join.tenant },
    endpointState: endpointState(1),
    callInvitation: callInvitation(c, offer, THROUGH_SERVER),
  };
}

/** The acknowledgement a `callAcceptance` waits for: without it the call ends (430). */
export function acknowledgeBody(c: Caller): Doc {
  return acknowledgement(callback(c, ''));
}

export function acceptanceReply(envelope: Doc): string {
  const url = typeof envelope.url === 'string' ? envelope.url.split('?')[0]! : '';
  const route = /^(https:\/\/[^?#]+\/callAgent\/[^/]+\/[^/]+\/)call\/acceptance\/?$/.exec(url);
  if (!route) return '';
  const accepted = pushedBody(envelope)?.callAcceptance;
  if (!accepted || typeof accepted !== 'object' || Array.isArray(accepted)) return '';
  const links = (accepted as Doc).links as Doc | undefined;
  if (typeof links?.acknowledgement === 'string' || typeof links?.mediaAcknowledgement === 'string') return '';
  return JSON.stringify(acknowledgement(route[1]!));
}

function acknowledgement(base: string): Doc {
  const cb = (path: string) => base + path;
  const names = ['acknowledgement', 'mediaRenegotiation', 'replacement', 'progress', 'mediaAnswer', 'newMediaOffer', 'redirection', 'balanceUpdate', 'acceptance', 'controlVideoStreaming', 'csrcInfo', 'end', 'retargetCompletion', 'transfer', 'transferAcceptance', 'transferCompletion', 'holdCompletion', 'resumeCompletion'];
  const links = Object.fromEntries(names.map((name) => [name, cb(`call/${name}/`)]));
  links.updateMediaDescriptions = cb('call/updateMediaDescriptions');
  return { callAcceptanceAcknowledgement: { links } };
}

export function registerOnLegBody(c: Caller): Doc {
  const ack = acknowledgeBody(c);
  const links = (ack.callAcceptanceAcknowledgement as Doc).links as Doc;
  for (const name of ['mediaAcknowledgement', 'rejection', 'dominantSpeakerInfo']) links[name] = callback(c, `call/${name}/`);
  return { ...ack, callParticipantUpdate: ack.callAcceptanceAcknowledgement };
}

export const KEEP_ALIVE_BODY: Doc = { callParticipantUpdate: {} };

export function notificationLinksBody(c: Caller): Doc {
  return {
    participants: { from: fromOf(c) },
    roster: { type: 'Delta', rosterUpdate: callback(c, 'conversation/rosterUpdate/') },
    links: conversationRequest(c, null, false).links,
  };
}

export function endpointMetadataBody(c: Caller): Doc {
  return { participants: { from: fromOf(c) }, endpointMetadata: { holographicCapabilities: 3 } };
}

export function answerNegotiationBody(c: Caller, answer: string, mediaLeg: string | null, callModalities: readonly string[], fresh = false, escalation = false): Doc {
  return {
    mediaAnswer: {
      callModalities,
      sender: fromOf(c),
      links: { mediaAcknowledgement: callback(c, 'call/mediaAcknowledgement/') },
      clientContentForMediaController: mediaController(c),
      mediaContent: { blob: answer, contentType: c.sdpType ?? SDP_TYPE, mediaLegId: mediaLeg, escalationOccurring: escalation, newOffer: fresh },
    },
  };
}

/** Refuses an offer this side could not answer, so the other side does not wait for one. */
export function negotiationFailureBody(c: Caller): Doc {
  return {
    mediaNegotiationFailure: { sender: fromOf(c), code: 488, subCode: 3102, phrase: 'CallEndReasonMediaAnswerError' },
    debugContent: { endpointId: c.endpoint },
  };
}

/** A link of a call's conversation, or where it would be when Teams left it out. */
export function conversationLink(created: Doc, name: string): string | null {
  const named = httpsOf((created.links as Doc | undefined)?.[name]);
  const controller = httpsOf(created.conversationController);
  if (named !== null || controller === null) return named;
  const [path = '', query] = controller.split('?', 2);
  return `${path.replace(/\/+$/, '')}/${name}${query === undefined ? '' : `?${query}`}`;
}

/** `updateEndpointState`'s body: whether this side's microphone is muted, as the others see it. Teams refuses a direct call's with a `group` call's properties. */
export function microphoneStateBody(c: Caller, isMuted: boolean, sequence: number, group: boolean): Doc {
  const state = endpointState(sequence);
  return { from: fromOf(c), endpointState: { ...state, ...(group ? { endpointProperties: { preheatProperties: 0 } } : {}), state: { isMuted } } };
}

/** `unmute`'s body: lifts the mute someone else put on this side. */
export function askUnmuteBody(c: Caller): Doc {
  return { from: fromOf(c), mediaTypes: ['audio'] };
}

/** `transferAcceptance`'s body, then `transferCompletion`'s: 0 once the new call is taken, else why it was not. */
export const TRANSFER_ACCEPTED: Doc = { transferAcceptance: {} };
export const TRANSFER_UNANSWERED = 480;
export const TRANSFER_FAILED = 500;
export function transferCompletedBody(code: number): Doc {
  return { transferCompletion: { code } };
}

/** `epconv`'s body calling the person a transfer names, with the transfer's own authorization. */
export function placeTransferredBody(c: Caller, transfer: Transfer, offer: string, target: string): Doc {
  const body = placeCallBody(c, [transfer.target], null, offer, target);
  Object.assign(body.callInvitation as Doc, { transferor: transfer.transferor, clientTransferContext: transfer.context });
  return body;
}

export type Renewal = 'change' | 'restart' | 'fresh';

/**
 * `renegotiate`'s body: this side's new offer, as Teams' web client sends one when
 * its camera or its shared screen starts or stops (`screen`), or to restart the
 * connection (`renewal`). Teams' answer comes to the `mediaAnswer` callback.
 */
export function renegotiateBody(c: Caller, offer: string, mediaLeg: string | null, callModalities: readonly string[], screen: boolean, renewal: Renewal = 'change'): Doc {
  const cb = (path: string) => callback(c, path);
  const mediaContent: Doc = { blob: offer, contentType: c.sdpType ?? SDP_TYPE, requiredFeatures: 'nonByPass', negotiationTag: `${c.participant};${screen ? 'ss' : 'v'}_1`, mediaLegId: mediaLeg };
  if (renewal !== 'change') mediaContent.newOffer = renewal === 'fresh';
  return {
    mediaNegotiation: {
      callModalities,
      sender: fromOf(c),
      links: { mediaAnswer: cb('call/mediaAnswer/'), rejection: cb('call/rejection/') },
      mediaContent,
    },
  };
}

/**
 * The first offer of a group call, or of a new connection to its media server,
 * with every section that may send told as receiving only (`descriptions`,
 * `mediaDescriptions`), as Teams' web client sends it: the later
 * `updateMediaDescriptions` go on from it.
 */
export function describeMedia(body: Doc, descriptions: Doc[]): Doc {
  const content = ((body.callInvitation ?? body.mediaNegotiation) as Doc | undefined)?.mediaContent;
  if (typeof content === 'object' && content !== null) (content as Doc).mediaDescriptions = { descriptions, requestId: 1 };
  return body;
}

/**
 * `updateMediaDescriptions`' body: what each section of a group call does now,
 * once this side's camera or its screen (`screen`) started or stopped. Teams
 * answers `Success.` and the roster then shows this side's stream so.
 */
export function updateMediaDescriptionsBody(c: Caller, descriptions: Doc[], screen: boolean, request: number): Doc {
  return { UpdateMediaDescriptions: { mediaDescriptions: { descriptions, negotiationTag: `${c.participant};${screen ? 'ss' : 'v'}_1`, requestId: request } } };
}

/** `applyChannelParameters`' body, as Teams' web client posts it before its camera first goes out: what the camera's section (`mid`) can send. */
export function cameraCapabilitiesBody(mid: string, sequence: number): Doc {
  const caps = { maxVideoSendCapabilities: { caps: { 'max-fps': 30, 'max-height': 1280, 'max-layers': 1, 'max-streams': 1, 'max-width': 1280, 'sequence-number': sequence } } };
  return { applyChannelParameters: { multiChannelParameter: { mids: [mid], mediaParameter: JSON.stringify(caps) } } };
}

/** `updateParticipantProperties`' body, as Teams' web client posts it when its screen share starts: this side's account named the sharer. */
export function screenSharerBody(c: Caller, sequence: number, operation: string): Doc {
  return {
    from: { id: c.mri, endpointId: c.endpoint, participantId: c.participant },
    to: [{ id: c.mri, propertyBag: { screenSharerAttributes: { sequenceNumber: sequence, value: { source: 1 } } } }],
    links: { updateParticipantPropertiesStatus: callback(c, 'conversation/updateParticipantPropertiesStatus/') },
    operationId: operation,
  };
}

/** The broker's next long poll: its lease is 30 s, and a call whose lease lapses dies. */
export function nextSubscription(answer: Doc): string | null {
  const next = answer.nextSubscribeUrl;
  return typeof next === 'string' && next.startsWith('https://') ? next : null;
}

export function leaveBody(c: Caller): Doc {
  return {
    participants: { from: fromOf(c) },
    conversationTransactionEnd: { reason: 'noError', code: 0, phrase: 'ConversationEndNoModalityConnected' },
  };
}

/** `attach`'s body, answering a ring here: this endpoint's callbacks, and the join of its conversation. */
export function attachBody(c: Caller, conversation: string, offered: boolean): Doc {
  const cb = (path: string) => callback(c, path);
  return {
    attach: { requireMediaContent: !offered, links: { end: cb('call/end/') }, locationContent: null, networkContent: null, areaContent: null },
    capabilities: null,
    endpointCapabilities: 73463,
    additionalActions: [{
      name: 'join',
      url: conversation,
      waitForResponse: true,
      input: {
        capabilities: null,
        endpointCapabilities: 73463,
        conversationRequest: {
          roster: { type: 'Delta', rosterUpdate: cb('conversation/rosterUpdate/') },
          links: {
            conversationEnd: cb('conversation/conversationEnd/'),
            conversationUpdate: cb('conversation/conversationUpdate/'),
            localParticipantUpdate: cb('conversation/localParticipantUpdate/'),
            addParticipantSuccess: cb('conversation/addParticipantSuccess/'),
            addParticipantFailure: cb('conversation/addParticipantFailure/'),
            receiveMessage: cb('conversation/receiveMessage/'),
          },
        },
        endpointMetadata: {},
        participants: { from: fromOf(c) },
      },
    }],
  };
}

/** An `attach`'s answer as a placed call's: one set of links, the conversation's first (`leave`), then the call's (`acceptance`, `subscribe`), and the conversation's controller. */
export function attached(answer: Doc): Doc | null {
  const invitation = (answer.callInvitation as Doc | undefined)?.links as Doc | undefined;
  const responses = answer.additionalActionResponses;
  const joined = Array.isArray(responses) ? ((responses[0] as Doc | undefined)?.output as Doc | undefined) : undefined;
  if (invitation === undefined || joined === undefined) return null;
  return { links: { ...invitation, ...((joined.links ?? {}) as Doc) }, conversationController: joined.conversationController ?? null };
}

/** `acceptance`'s body: the answer in Teams' dialect, under the offer's media leg. */
export function acceptBody(c: Caller, answer: string, mediaLeg: string | null, callModalities: readonly string[]): Doc {
  const cb = (path: string) => callback(c, path);
  return {
    callAcceptance: {
      acceptedBy: fromOf(c),
      acceptedCallModalities: callModalities,
      capabilities: null,
      endpointCapabilities: 73463,
      clientEndpointCapabilities: 114259690,
      links: {
        mediaRenegotiation: cb('call/mediaRenegotiation/'), transfer: cb('call/transfer/'), replacement: cb('call/replacement/'),
        balanceUpdate: cb('call/balanceUpdate/'), retargetCompletion: cb('call/retargetCompletion/'),
        controlVideoStreaming: cb('call/controlVideoStreaming/'), updateMediaDescriptions: cb('call/updateMediaDescriptions'),
      },
      clientContentForMediaController: mediaController(c),
      mediaContent: { blob: answer, contentType: c.sdpType ?? SDP_TYPE, mediaLegId: mediaLeg },
      pstnContent: { emergencyCallCountry: '', platformName: CALL_CLIENT, publicApiCall: false },
      callKeepAliveInterval: null,
    },
  };
}
