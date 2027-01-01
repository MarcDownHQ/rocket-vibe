/**
 * A Teams group call's data channel (`datachannel.rs` in crates/rv-teams;
 * brain/architecture/native-calls.md): its media server sends a video only on a
 * section this side asked for it by name. Each message is a frame, or several:
 * `0x1` and the header's remaining length on 12 bits, a kind (18 for the JSON
 * this side speaks, with `0x80` on a message's first frame), the frame's number,
 * how many more the message takes, the sender's stream id, the receivers' count
 * and stream ids, `0x01` (all big-endian), then a JSON array.
 */

import type { ScreenWish } from '@rocket-vibe/provider-api/calls';
import type { Label } from './calling.ts';

/** The label the web client gives the channel. */
export const LABEL = 'main-channel';

/** The media server's own address on the channel. */
const SERVER = 0xfffffffc;
const JSON_KIND = 18;
const FIRST = 0x80;

/** A video section Teams sends on, in a group call: what its media server is asked to send there names it by `streamId`. */
export type VideoSlot = {
  streamId: number;
  /** The stream id its track has on this side. */
  stream: string;
  label: Label;
  mid: string;
};

/** A video someone in the call sends, by the roster's stream id. */
export type Source = {
  id: number;
  screen: boolean;
  /** Whether it sends now. */
  live: boolean;
};

const u32be = (n: number) => [(n >>> 24) & 0xff, (n >>> 16) & 0xff, (n >>> 8) & 0xff, n & 0xff];

/** This side of the channel: its address (the data section's stream id) and the counters its messages carry. */
export class Channel {
  private readonly address: number;
  private sent = 0;
  private requests = 0;

  constructor(address: number) {
    this.address = address;
  }

  private frame(message: unknown): Uint8Array {
    const head = [0x10, 0x0f, FIRST | JSON_KIND, (this.sent >>> 8) & 0xff, this.sent & 0xff, 0, ...u32be(this.address), 1, ...u32be(SERVER), 1];
    const body = new TextEncoder().encode(JSON.stringify([message]));
    this.sent = (this.sent + 1) & 0xffff;
    const out = new Uint8Array(head.length + body.length);
    out.set(head);
    out.set(body, head.length);
    return out;
  }

  /** The first message, with what this side takes and sends. */
  syn(): Uint8Array {
    return this.frame({ client_capabilities: ['dsh', 'bwe', 'sr', 'ssbwe', 'leave', 'vdclc', 'heartbeat'], type: 'syn' });
  }

  /** Sent every second, as the server sends its own. */
  heartbeat(): Uint8Array {
    return this.frame({ state: 0, type: 'heartbeat' });
  }

  /** Asks for `source` (a roster's stream id) on the section of `stream`, or for nothing there with null. */
  subscribe(stream: number, source: number | null, screen: boolean): Uint8Array {
    return this.sr(this.request(stream, source, screen));
  }

  /** Asks for `source` on the section of `stream` (or nothing there with null): the request, numbered on from the last. */
  request(stream: number, source: number | null, screen: boolean): Record<string, unknown> {
    this.requests += 1;
    const format = screen
      ? { 'max-fps': 1500, 'max-fs': 8160, 'max-mbps': 135000, 'profile-level-id': '64001f' }
      : { 'max-fps': 3000, 'max-fs': 8160, 'max-mbps': 244800, 'profile-level-id': '64001f' };
    return { controlInfo: { fmtParams: [format], sourceId: source ?? -1, streamMsid: stream }, sequenceNumber: this.requests };
  }

  /** A request made already, framed for the data channel. */
  sr(request: Record<string, unknown>): Uint8Array {
    return this.frame({ controlVideoStreaming: request, type: 'sr' });
  }
}

/** The JSON messages of one frame; none for a frame of another kind, or a part. */
export const messages = (frame: Uint8Array): Record<string, unknown>[] => new Inbox().take(frame);

/** The server's messages put together from their frames. */
export class Inbox {
  private parts: Uint8Array[] = [];
  /** The number of the frame that goes on with `parts`. */
  private next: number | null = null;

  /** The JSON messages `frame` completes; none for a frame of another kind. */
  take(frame: Uint8Array): Record<string, unknown>[] {
    const [head, length, kind, high, low, more] = frame;
    if (head === undefined || length === undefined || kind === undefined || high === undefined || low === undefined || more === undefined) return [];
    if (head >> 4 !== 1 || (kind & ~FIRST) !== JSON_KIND) return [];
    const number = (high << 8) | low;
    if ((kind & FIRST) !== 0) this.parts = [];
    else if (this.next !== number) {
      this.next = null;
      return [];
    }
    this.parts.push(frame.subarray((((head & 0xf) << 8) | length) + 1));
    this.next = more > 0 ? (number + 1) & 0xffff : null;
    if (more > 0) return [];
    const body = new Uint8Array(this.parts.reduce((size, part) => size + part.length, 0));
    let at = 0;
    for (const part of this.parts) {
      body.set(part, at);
      at += part.length;
    }
    this.parts = [];
    try {
      const parsed = JSON.parse(new TextDecoder().decode(body)) as unknown;
      return Array.isArray(parsed) ? (parsed as Record<string, unknown>[]) : [];
    } catch {
      return [];
    }
  }
}

type Doc = Record<string, unknown>;
const isDoc = (v: unknown): v is Doc => typeof v === 'object' && v !== null && !Array.isArray(v);
const listed = (v: unknown): unknown[] => v === undefined ? [] : Array.isArray(v) ? v : [v];

/** From `max-fs=3600;KeyFrame=1`, or an object of the same names. */
function readWish(format: unknown): ScreenWish {
  const pairs = typeof format === 'string' ? new Map(format.split(';').map((pair) => [pair.split('=')[0]!.trim(), pair.split('=')[1]?.trim()])) : null;
  const value = (name: string): number | null => {
    const given = pairs !== null ? pairs.get(name) : isDoc(format) ? format[name] : undefined;
    const number = typeof given === 'number' ? given : typeof given === 'string' && given.trim() !== '' ? Number(given) : NaN;
    return number >= 0 ? number : null;
  };
  const whole = (n: number | null) => n === null ? null : n > 0 ? Math.max(1, Math.trunc(n)) : 0;
  const blocks = whole(value('max-fs')), hundredths = value('max-fps'), pace = value('max-mbps');
  const rates = [hundredths === null ? null : hundredths / 100, pace !== null && pace > 0 && blocks !== null && blocks > 0 ? pace / blocks : null];
  const rate = rates.filter((r) => r !== null);
  return { blocks, rate: rate.length === 0 ? null : whole(Math.min(...rate)), bits: whole(value('max-br')), fresh: (value('KeyFrame') ?? 0) > 0 };
}

/** What the media server takes of this side's videos, from a data channel's message or a push's `controlVideoStreaming`, each with the stream id the server gave the video. */
export function wishesOf(message: unknown): [number, ScreenWish][] {
  if (!isDoc(message)) return [];
  return listed(message.controlInfo ?? message).flatMap((entry): [number, ScreenWish][] => {
    if (!isDoc(entry) || typeof entry.sourceId !== 'number') return [];
    const layers = [...listed(entry.fmtParams), ...listed(entry.fmtParamsList)].map(readWish);
    const size = (layer: ScreenWish) => layer.blocks ?? Infinity;
    const largest = layers.reduce<ScreenWish | null>((best, layer) => best !== null && size(best) > size(layer) ? best : layer, null);
    return [[entry.sourceId, { ...(largest ?? NO_CEILING), fresh: layers.some((layer) => layer.fresh) }]];
  });
}

const NO_CEILING: ScreenWish = { blocks: null, rate: null, bits: null, fresh: false };
/** Complete pictures of this side's screen go out no closer than this. */
const COMPLETE_MS = 500;

/** The server's wishes of this side's shared screen: each told to the engine once, however often it comes, and complete pictures kept apart. Mirrors `Wished` in `crates/rv-teams/src/datachannel.rs`. */
export class Wished {
  /** The last push's number; the data channel's messages have none. */
  private sequence = -Infinity;
  private last: ScreenWish | null = null;
  private complete = -Infinity;
  private owed = false;

  /** What the engine is to be told now of a `wish`. */
  hear(sequence: number | null, wish: ScreenWish, now: number): ScreenWish | null {
    if (sequence !== null) {
      if (sequence <= this.sequence) return null;
      this.sequence = sequence;
    }
    const ceiling = { ...wish, fresh: false }, { last } = this;
    const changed = last === null || last.blocks !== ceiling.blocks || last.rate !== ceiling.rate || last.bits !== ceiling.bits;
    this.last = ceiling;
    if (ceiling.blocks === 0 || ceiling.rate === 0 || ceiling.bits === 0) {
      this.owed = false;
      return changed ? ceiling : null;
    }
    if (!changed && !wish.fresh) return null;
    if (now - this.complete >= COMPLETE_MS) return this.completes(now, ceiling);
    this.owed ||= changed || sequence !== null;
    return changed ? ceiling : null;
  }

  private completes(now: number, ceiling: ScreenWish): ScreenWish {
    this.complete = now;
    this.owed = false;
    return { ...ceiling, fresh: true };
  }

  /** When a complete picture put off is to go. */
  get at(): number | null {
    return this.owed ? this.complete + COMPLETE_MS : null;
  }

  due(now: number): ScreenWish | null {
    return this.at !== null && this.at <= now && this.last !== null ? this.completes(now, this.last) : null;
  }

  /** The share ended: the next one's first wish counts as new. */
  over(): void {
    this.last = null;
    this.complete = -Infinity;
    this.owed = false;
  }
}

/** What came of the shared screen shown, counted since its connection opened. */
export type Received = { pictures: number; packets: number };

/** The waits before a shared screen no picture came of is asked for again, the last one for good. */
const AGAIN_MS = [2000, 4000, 8000, 15000] as const;
/** How long packets may come without a picture before a shared screen counts as frozen. */
const FROZEN_MS = 5000;
/** How long the pictures of the screen shown before may still come. */
const TRAILING_MS = 1000;

/** A shared screen asked of the media server, which may lose the request or stop sending: asked for again until its pictures come, and when they freeze. Mirrors `Watch` in `crates/rv-teams/src/datachannel.rs`. */
export class Watch {
  /** When the screen is to be asked for again. */
  at: number | null = null;
  private asked = 0;
  private readonly from: number;
  private last: Received;
  private plays = false;
  private starving: number | null = null;

  /** The screen was just asked for; `last` is what came on its section until now, `after` whether of another screen. */
  constructor(last: Received, after: boolean, now: number) {
    this.last = last;
    this.from = after ? now + TRAILING_MS : now;
    this.asks(now);
  }

  private asks(now: number): void {
    this.at = now + AGAIN_MS[Math.min(this.asked, AGAIN_MS.length - 1)]!;
    this.asked += 1;
  }

  /** Whether the screen is to be asked for again now. */
  due(now: number): boolean {
    const due = this.at !== null && this.at <= now;
    if (due) this.asks(now);
    return due;
  }

  /** Told about every second what came so far. */
  received(told: Received, now: number): void {
    const before = this.last;
    this.last = told;
    if (now < this.from) return;
    // A new connection counts from zero again.
    if (told.pictures < before.pictures ? told.pictures > 0 : told.pictures > before.pictures) {
      this.plays = true;
      this.at = null;
      this.asked = 0;
      this.starving = null;
    } else if (told.packets === before.packets) {
      // A still screen sends nothing.
      this.starving = null;
    } else if (this.plays) {
      this.starving ??= now;
      if (now - this.starving < FROZEN_MS) return;
      this.plays = false;
      this.starving = null;
      this.at = now;
    }
  }
}

/** A request: the section's stream id, the source asked for there (null for none), and whether a screen's. */
export type Request = [number, number | null, boolean];

/** Which video goes on which of this side's sections. */
export class Routing {
  /** The source on each section, by the section's stream id, and whose it is. */
  private routed = new Map<number, [number, string]>();
  /** The screens shared now, the newest last. */
  private screens: number[] = [];

  /**
   * The requests that bring `sources` (by whose they are) onto `slots`: a source
   * that stopped leaves its section, a new one takes a free section of its kind,
   * in order. Cameras past the free sections are not shown; of the screens, the newest are.
   */
  plan(slots: readonly VideoSlot[], sources: ReadonlyMap<string, readonly Source[]>): Request[] {
    const sent: [string, Source][] = [...sources.keys()].sort()
      .flatMap((who) => sources.get(who)!.filter((s) => s.live).map((s): [string, Source] => [who, s]));
    const shared = sent.filter(([, s]) => s.screen).map(([, s]) => s.id);
    this.screens = [...this.screens.filter((id) => shared.includes(id)), ...shared.filter((id) => !this.screens.includes(id))];
    const room = slots.filter((s) => s.label === 'screen').length;
    const older = this.screens.slice(0, Math.max(0, this.screens.length - room));
    const live = sent.filter(([, s]) => !older.includes(s.id));
    const requests: Request[] = [];
    for (const id of [...this.routed.keys()].sort((a, b) => a - b)) {
      const [source, member] = this.routed.get(id)!;
      const slot = slots.find((s) => s.streamId === id);
      if (slot === undefined || !live.some(([who, s]) => who === member && s.id === source && s.screen === (slot.label === 'screen'))) {
        this.routed.delete(id);
        if (slot !== undefined) requests.push([id, null, slot.label === 'screen']);
      }
    }
    for (const [who, source] of live) {
      if ([...this.routed.values()].some(([id]) => id === source.id)) continue;
      const label: Label = source.screen ? 'screen' : 'camera';
      const slot = slots.find((s) => s.label === label && !this.routed.has(s.streamId));
      if (slot === undefined) continue;
      this.routed.set(slot.streamId, [source.id, who]);
      requests.push([slot.streamId, source.id, source.screen]);
    }
    return requests;
  }

  /** The requests for the screens shown, made anew. */
  asked(slots: readonly VideoSlot[]): Request[] {
    return slots.flatMap((slot): Request[] => {
      const routed = this.routed.get(slot.streamId);
      return routed === undefined || slot.label !== 'screen' ? [] : [[slot.streamId, routed[0], true]];
    });
  }

  /** Whose video each section shows: its stream on this side, whose, and whether it is a screen. */
  shown(slots: readonly VideoSlot[]): { stream: string; member: string; screen: boolean }[] {
    return slots.flatMap((slot) => {
      const routed = this.routed.get(slot.streamId);
      return routed === undefined ? [] : [{ stream: slot.stream, member: routed[1], screen: slot.label === 'screen' }];
    });
  }
}
