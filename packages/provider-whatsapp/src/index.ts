/**
 * A WhatsApp account as a provider: the engine runs in the Android process
 * (`modules/whatsapp`, the desktop helper's Go code) and outlives this
 * object; the provider attaches to it, asks for a replay, projects its
 * frames into the account's database (`projection.ts`) and turns the
 * screens' actions into engine commands. Nothing goes through a server of
 * ours. Mirrors `rv-core/src/whatsapp_session.rs`.
 */

import type { Session } from '@rocket-vibe/provider-api/session';
import { unicodeOfShortcode } from '@rocket-vibe/provider-api/emojis';
import type { Capabilities, ExportProgress, ExportResult, ExportRun, FileOutbox, Listener, Provider } from '@rocket-vibe/provider-api/provider';
import { WhatsAppFiles, type FilePreparer } from './files.ts';
import type { Store } from '@rocket-vibe/provider-api/sync';
import type { WhatsAppNative } from './native.ts';
import { fallbackName, parseFrame, type WaCall, type WaFrame, type WaProfile } from './frames.ts';
import type { CallSignal, NativeCalls, PcmCallEngine } from '@rocket-vibe/provider-api/calls';
import type { DdpEvent } from '@rocket-vibe/provider-api/ddp';
import { STREAM_NOTIFY_ROOM_TYPING, TYPING_ACTIVITY } from '@rocket-vibe/provider-api/typing';
import { WhatsAppProjection, type WaLabels } from './projection.ts';

export type { FilePreparer, PreparedFile } from './files.ts';

export const WHATSAPP_CAPABILITIES: Capabilities = {
  editing: true, deletion: true, reactions: true, files: true, quotes: true, marks: false, threads: false,
  typing: true, presence: false, push: false, e2ee: false, customEmojis: false,
  roomFavorites: true, videoCall: true, search: false, threadTemplate: 'tmid',
};

/** The `DdpEvent` collection a call frame is emitted on. */
export const WHATSAPP_CALL = 'whatsapp-call';

/** What a call frame means to the ring: a call ringing, audio or video, or one no longer ringing. */
export function whatsappCallSignal(call: WaCall, callerName: string | null): CallSignal | null {
  if (call.state === 'ringing') {
    return { kind: 'ring', rid: call.group || call.from, messageId: call.id, callId: call.id, callerId: call.from, callerName };
  }
  return call.state === 'ended' ? { kind: 'rung-over' } : null;
}

/** Runs a call carried here, its audio on `engine`, from the engine's call frames. */
export async function carryWhatsAppCall(
  account: { command: (value: Record<string, unknown>) => Promise<boolean>; onCall: (listener: (call: WaCall) => void) => () => void },
  id: string, engine: PcmCallEngine, nameOf: (jid: string) => string, newId: () => string, members?: string[],
): Promise<void> {
  const outgoing = id.startsWith('wa:');
  const peer = outgoing ? id.slice(3) : '';
  let callId = outgoing ? `rv-${newId()}` : id;
  let from = peer;
  let connected = false;
  let roster: string[] | undefined;
  const publish = () => {
    if (connected && roster && !done) void engine.roster(roster.map(id => ({ id, name: nameOf(id), muted: false })));
  };
  let done = false;
  let opened: (address: string) => void = () => {};
  let failed: (reason: string) => void = () => {};
  const audio = new Promise<string>((resolve, reject) => { opened = resolve; failed = (r) => reject(new Error(r)); });
  const stop = account.onCall((call) => {
    if (call.id !== callId || done) return;
    if (call.state === 'placed' && call.audio) { callId = call.audio; return; }
    if (call.from) from = call.from;
    if (call.state === 'connecting' && call.audio) {
      roster = call.members ?? (outgoing ? undefined : [from]);
      opened(call.audio);
    } else if (call.state === 'roster' || call.state === 'active') {
      roster = call.members ?? [from];
      publish();
    }
    else if (call.state === 'ended') {
      done = true;
      stop();
      failed(call.reason || 'ended');
      void engine.ended('remote_ended');
    }
  });
  const sent = outgoing
    ? await account.command({ type: 'place_call', id: callId, chat: peer, ...(members ? { members } : {}) })
    : await account.command({ type: 'accept_call', id: callId });
  if (!sent) { stop(); throw new Error('not_connected'); }
  const timeout = setTimeout(() => failed('no_answer'), 30_000);
  try {
    await engine.connect(await audio);
  } catch (error) {
    done = true;
    stop();
    void account.command({ type: 'hangup_call', id: callId }).catch(() => {});
    throw error;
  } finally {
    clearTimeout(timeout);
  }
  connected = true;
  publish();
  const unwatch = engine.microphone((on) => { void account.command({ type: 'mute_call', id: callId, text: on ? 'off' : 'on' }).catch(() => {}); });
  void engine.left().then(() => {
    unwatch();
    if (done) return;
    done = true;
    stop();
    void account.command({ type: 'hangup_call', id: callId }).catch(() => {});
  });
}

/** The account's state id, from its `whatsapp://<state>` address. */
export function whatsappState(baseUrl: string): string | null {
  const match = /^whatsapp:\/\/([0-9a-f]{24})$/.exec(baseUrl);
  return match ? match[1]! : null;
}

export class WhatsAppError extends Error {
  readonly code: string;
  constructor(code: string) {
    super(code);
    this.code = code;
  }
}

const unsupported = async (): Promise<never> => { throw new WhatsAppError('unsupported_feature'); };
const noSubscription = () => () => {};

/**
 * A reply as the composer sends it, `[ ](<permalink>?msg=<id>) text`
 * (`lib/quote.ts`): the quoted message's id and the text. Anything else is
 * plain text.
 */
export function splitReply(text: string): { reply: string | null; text: string } {
  const match = /^\s*\[ ?\]\(([^)\s]+)\)\s?/.exec(text);
  const msg = match ? /[?&]msg=([^&)\s]+)/.exec(match[1]!) : null;
  if (!match || !msg) return { reply: null, text };
  try {
    return { reply: decodeURIComponent(msg[1]!), text: text.slice(match[0].length) };
  } catch {
    return { reply: null, text };
  }
}

/** WhatsApp forgets a "typing" after about 25 s: it is said again while it lasts. */
const TYPING_REPEAT_MS = 10_000;

/** A send's id, as WhatsApp's own clients make them: 16 random bytes, upper-case hex. */
function messageId(random: () => Uint8Array): string {
  return [...random()].map((b) => b.toString(16).padStart(2, '0')).join('').toUpperCase();
}

/** Writes a profile photo the engine sent inline, before the rows name its version. */
export type PhotoWriter = (jid: string, data: string) => Promise<void>;

/** A download is given up after this long; the engine's own limit is five minutes. */
const DOWNLOAD_TIMEOUT = 6 * 60_000;

/** The engine of one account, attached: frames in, commands out. */
export class WhatsAppAccount {
  readonly state: string;
  readonly projection: WhatsAppProjection;
  private readonly native: WhatsAppNative;
  private readonly writePhoto: PhotoWriter;
  private detach: (() => void) | null = null;
  /** Downloads asked for, by message id: one engine request each, however many screens wait. */
  private readonly downloads = new Map<string, { promise: Promise<string>; resolve: (path: string) => void }>();
  /** Photos are written in order, so a later version never loses to an earlier write. */
  private photos: Promise<void> = Promise.resolve();

  constructor(state: string, native: WhatsAppNative, projection: WhatsAppProjection, writePhoto: PhotoWriter = async () => {}) {
    this.state = state;
    this.native = native;
    this.projection = projection;
    this.writePhoto = writePhoto;
  }

  /** Who types where, for the room screens (`lib/typing.ts` reads it as `user-activity`). */
  private readonly typing = new Set<(event: DdpEvent) => void>();
  /** The file queue, told when an upload is recorded or refused. */
  files: WhatsAppFiles | null = null;

  /** Every call frame, for the ring and for a call carried here. */
  private readonly calls = new Set<(call: WaCall) => void>();

  onCall(listener: (call: WaCall) => void): () => void {
    this.calls.add(listener);
    return () => { this.calls.delete(listener); };
  }

  onTyping(listener: (event: DdpEvent) => void): () => void {
    this.typing.add(listener);
    return () => { this.typing.delete(listener); };
  }

  private receive(frame: WaFrame): void {
    if (frame.type === 'sent') void this.files?.settled(frame.id);
    if (frame.type === 'error' && frame.id !== undefined) void this.files?.refused(frame.id, frame.code);
    if (frame.type === 'message' && frame.message.mine) {
      const id = frame.message.id;
      void this.files?.settled(id.slice(id.lastIndexOf(':') + 1));
    }
    if (frame.type === 'typing') {
      const { chat, sender, state } = frame.typing;
      const event: DdpEvent = { collection: STREAM_NOTIFY_ROOM_TYPING, eventKey: `${chat}/user-activity`,
        args: [this.projection.nameOf(sender), state === 'paused' ? [] : [TYPING_ACTIVITY]] };
      for (const listener of this.typing) listener(event);
      return;
    }
    if (frame.type === 'call') {
      for (const listener of this.calls) listener(frame.call);
      const event: DdpEvent = { collection: WHATSAPP_CALL, eventKey: frame.call.id, args: [frame.call] };
      for (const listener of this.typing) listener(event);
      return;
    }
    if (frame.type === 'favorite_result') {
      this.favorites.get(frame.id)?.(frame.ok);
      return;
    }
    if (frame.type === 'profile') {
      this.profiles.get(frame.id)?.(frame.profile);
      this.profiles.delete(frame.id);
      return;
    }
    if (frame.type === 'error' && frame.id !== undefined && this.profiles.has(frame.id)) {
      this.profiles.get(frame.id)?.(null);
      this.profiles.delete(frame.id);
      return;
    }
    if (frame.type === 'found') {
      this.searches.get(frame.id)?.(frame.people ?? []);
      this.searches.delete(frame.id);
      return;
    }
    if (frame.type === 'file') {
      this.downloads.get(frame.id)?.resolve(frame.path ?? '');
      this.downloads.delete(frame.id);
      return;
    }
    if (frame.type === 'export_progress') {
      this.exports.get(frame.id)?.progress({ messages: frame.messages, oldestTs: frame.oldest_ts });
      return;
    }
    if (frame.type === 'export_done') {
      const run = this.exports.get(frame.id);
      this.exports.delete(frame.id);
      run?.done({ path: frame.path, messages: frame.messages, complete: frame.complete, reason: frame.complete ? null : (frame.reason ?? 'phone_unreachable'), missingMedia: frame.missing_media ?? 0 });
      return;
    }
    if (frame.type === 'avatar') {
      // A removal waits behind a write still going, or it would be overtaken.
      const data = frame.data ?? '';
      this.photos = this.photos
        .then(() => (data !== '' ? this.writePhoto(frame.jid, data) : undefined))
        .then(() => this.projection.apply(frame), () => {});
      return;
    }
    this.projection.apply(frame);
  }

  /** Searches answered by the engine's `found` frames, by request id. */
  private readonly searches = new Map<string, (people: { jid: string; name: string }[]) => void>();

  /** The phone's contacts and groups matching a name, or the person behind a number WhatsApp confirms. */
  search(text: string, group?: string): Promise<{ jid: string; name: string }[]> {
    const id = Math.random().toString(16).slice(2, 18);
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => { this.searches.delete(id); reject(new WhatsAppError('search_failed')); }, 20_000);
      this.searches.set(id, (people) => { clearTimeout(timer); resolve(people); });
      this.command(group ? { type: 'call_members', id, chat: group } : { type: 'search', id, text }).then((running) => {
        if (!running) { this.searches.delete(id); clearTimeout(timer); reject(new WhatsAppError('not_connected')); }
      }, () => { this.searches.delete(id); clearTimeout(timer); reject(new WhatsAppError('not_connected')); });
    });
  }

  private readonly favorites = new Map<string, (ok: boolean) => void>();

  async setFavorite(id: string, chat: string, present: boolean): Promise<void> {
    if (!this.projection.favoritesEditable) throw new WhatsAppError('favorites_unavailable');
    return new Promise((resolve, reject) => {
      const finish = (ok: boolean) => {
        clearTimeout(timer);
        this.favorites.delete(id);
        if (ok) resolve(); else reject(new WhatsAppError('favorite_failed'));
      };
      const timer = setTimeout(() => finish(false), 30_000);
      this.favorites.set(id, finish);
      this.command({ type: 'favorite', id, chat, present }).then(
        running => { if (!running) finish(false); }, () => finish(false),
      );
    });
  }

  /** Profiles answered by the engine's `profile` frames, by request id; null for a refusal. */
  private readonly profiles = new Map<string, (profile: WaProfile | null) => void>();

  /** One person's name, number and about text, asked of WhatsApp. */
  profile(jid: string): Promise<WaProfile> {
    const id = Math.random().toString(16).slice(2, 18);
    return new Promise((resolve, reject) => {
      const fail = (code: string) => { this.profiles.delete(id); clearTimeout(timer); reject(new WhatsAppError(code)); };
      const timer = setTimeout(() => fail('profile_failed'), 20_000);
      this.profiles.set(id, (profile) => {
        clearTimeout(timer);
        if (profile === null) reject(new WhatsAppError('profile_failed')); else resolve(profile);
      });
      this.command({ type: 'profile', id, chat: jid }).then(
        (running) => { if (!running) fail('not_connected'); },
        () => fail('not_connected'),
      );
    });
  }

  /** Exports under way, by request id: their progress and their end. */
  private readonly exports = new Map<string, { progress: (p: ExportProgress) => void; done: (result: ExportResult) => void }>();

  /** The whole chat written by the engine in WhatsApp's export format, into `directory`. */
  export(chat: string, directory: string, media: boolean, progress: (p: ExportProgress) => void): ExportRun {
    const id = Math.random().toString(16).slice(2, 18);
    const failed = (reason: string): ExportResult => ({ path: '', messages: 0, complete: false, reason, missingMedia: 0 });
    const done = new Promise<ExportResult>((resolve) => {
      this.exports.set(id, { progress, done: resolve });
      this.command({ type: 'export', id, chat, path: directory, media }).then(
        (running) => { if (!running && this.exports.delete(id)) resolve(failed('not_connected')); },
        () => { if (this.exports.delete(id)) resolve(failed('not_connected')); },
      );
    });
    return { done, cancel: () => { void this.command({ type: 'export_cancel', id }).catch(() => {}); } };
  }

  /** A message's attachment as a local file path, downloaded and decrypted by the engine on first use. */
  download(id: string): Promise<string> {
    const pending = this.downloads.get(id);
    if (pending !== undefined) return pending.promise;
    let resolve!: (path: string) => void;
    const promise = new Promise<string>((done, fail) => {
      const timer = setTimeout(() => { this.downloads.delete(id); fail(new WhatsAppError('download_failed')); }, DOWNLOAD_TIMEOUT);
      resolve = (path) => {
        clearTimeout(timer);
        if (path === '') fail(new WhatsAppError('download_failed')); else done(path);
      };
    });
    this.downloads.set(id, { promise, resolve });
    this.command({ type: 'download', id }).then((running) => { if (!running) resolve(''); }, () => resolve(''));
    return promise;
  }

  /** Starts the engine if this process does not run it yet, then asks for everything again. */
  async attach(): Promise<void> {
    if (this.detach === null) {
      const subscription = this.native.addListener('frame', (event) => {
        if (event.state !== this.state) return;
        const frame = parseFrame(event.frame);
        if (frame !== null) this.receive(frame);
      });
      this.detach = () => subscription.remove();
    }
    await this.native.start(this.state);
    await this.command({ type: 'replay' });
  }

  /** Stops listening; the engine keeps running for the next attach. */
  release(): void {
    this.detach?.();
    this.detach = null;
    for (const pending of this.downloads.values()) pending.resolve('');
    this.downloads.clear();
    for (const finish of this.favorites.values()) finish(false);
    for (const run of this.exports.values()) run.done({ path: '', messages: 0, complete: false, reason: 'not_connected', missingMedia: 0 });
    this.exports.clear();
  }

  command(value: Record<string, unknown>): Promise<boolean> {
    return this.native.handle(this.state, JSON.stringify(value));
  }
}

export function createWhatsAppProvider(
  session: Session,
  store: Store,
  native: WhatsAppNative,
  labels: WaLabels,
  random: () => Uint8Array,
  describeError: Provider['describeError'],
  writePhoto?: PhotoWriter,
  prepareFile?: FilePreparer,
): Provider & { whatsapp: WhatsAppAccount } {
  const state = whatsappState(session.baseUrl);
  if (state === null) throw new WhatsAppError('invalid_account');
  const projection = new WhatsAppProjection(store, { userId: session.userId, username: session.username }, labels);
  const account = new WhatsAppAccount(state, native, projection, writePhoto);
  let invitation: { id: string; room: string; members: string[] } | null = null;
  let typingSent: { rid: string; at: number } | null = null;
  const run = async (value: Record<string, unknown>) => {
    if (!(await account.command(value))) throw new WhatsAppError('not_connected');
  };
  const listener: Listener = {
    get state() {
      const s = projection.status.state;
      return s === 'connected' ? 'authenticated' : s === 'connecting' || s === 'loaded' ? 'connecting' : 'closed';
    },
    connect: () => account.attach(),
    close: () => account.release(),
    checkAlive: async () => projection.status.state === 'connected',
    subscribe: noSubscription, onEvent: (fn) => account.onTyping(fn),
    onLoss: (fn) => projection.subscribe(() => { if (projection.status.state !== 'connected') fn(); }),
    armedSubscriptions: async () => {}, reset: () => {},
  };
  const noFiles: FileOutbox = {
    progress: new Map(), subscribe: noSubscription, validate: unsupported,
    send: unsupported, process: async () => {}, retry: unsupported, discard: async () => {},
  };
  return {
    whatsapp: account,
    identity: { kind: 'whatsapp', origin: session.baseUrl, accountId: session.userId, instanceId: null, generation: null },
    describeError,
    capabilities: WHATSAPP_CAPABILITIES,
    listener,
    callSignal: (event: DdpEvent) => {
      if (event.collection !== WHATSAPP_CALL) return null;
      const call = event.args[0] as WaCall;
      return whatsappCallSignal(call, call.from ? projection.nameOf(call.from) : null);
    },
    calls: {
      available: async () => true,
      callMembers: (room) => account.search('', room),
      memo: () => true,
      start: async (room, _membership, alive, members) => {
        if (!room.endsWith('@g.us')) return `wa:${room}`;
        if (!alive() || !members?.length || members.length > 31) throw new WhatsAppError('invalid_members');
        const id = `wa-group:${messageId(random)}`;
        invitation = { id, room, members: [...members] };
        return id;
      },
      join: async (id) => id,
      decline: async (id) => { await run({ type: 'reject_call', id }); },
      carryPcm: async (id, engine) => {
        const group = invitation?.id === id ? invitation : null;
        if (id.startsWith('wa-group:') && !group) throw new WhatsAppError('invalid_members');
        if (group) invitation = null;
        await carryWhatsAppCall(account, group ? `wa:${group.room}` : id, engine, (jid) => projection.nameOf(jid), () => messageId(random), group?.members);
      },
    } satisfies NativeCalls,
    translator: { translateEvent: () => ({ kind: 'silence' }), toMessage: () => null, toRoom: () => null, toSubscription: () => null },
    privateNote: () => null,
    historyRange: unsupported, fetchMessage: unsupported, historyPage: 0,
    actions: {
      roomInfo: unsupported,
      get roomFavorite() {
        return projection.favoritesEditable
          ? { edit: (rid: string, present: boolean) => account.setFavorite(messageId(random), rid, present) }
          : undefined;
      },
      react: (_rid, mid, emoji, put) => run({ type: 'react', id: mid, text: put ? unicodeOfShortcode(emoji) ?? emoji : '' }),
      edit: (_rid, mid, text) => run({ type: 'edit', id: mid, text }),
      delete: (_rid, mid) => run({ type: 'delete', id: mid }),
      pin: unsupported, unpin: unsupported, star: unsupported,
      listPinned: async () => [], listStarred: async () => [],
      markRead: (rid) => run({ type: 'read', chat: rid }),
      exportChat: (rid, directory, media, progress) => account.export(rid, directory, media, progress),
      // A chat is its JID: a contact's is listed before its first message, so its screen has a room.
      openOrCreateDm: async (username, uid) => {
        // From a search: `uid` is the JID and `username` the name found for it.
        const jid = uid ?? username;
        await projection.startChat(jid, uid !== undefined ? username : undefined);
        return { rid: jid, rawRoom: {} };
      },
    },
    initialSubscriptions: () => [], roomSubscriptions: () => [],
    // The engine replays its whole cache: there is no older page to ask for.
    loadHistory: async () => ({ oldest: null }),
    loadThread: async () => {},
    createOutbox: () => ({
      send: async (rid, raw) => {
        const id = messageId(random);
        const { reply, text } = splitReply(raw);
        await run({ type: 'send', id, chat: rid, text, ...(reply !== null ? { reply } : {}) });
        return `${rid}:${id}`;
      },
      process: async () => {}, retry: async () => {}, discard: async () => {},
    }),
    createUploadQueue: (store) => {
      if (prepareFile === undefined) return noFiles;
      account.files = new WhatsAppFiles(store, (value) => account.command(value), prepareFile, () => messageId(random));
      return account.files;
    },
    catchUpGlobal: async () => {}, catchUpRoom: async () => {}, reconcile: async () => {},
    readProfile: async ({ uid, dm, username }) => {
      const jid = uid ?? dm ?? username;
      if (jid === undefined || jid.endsWith('@g.us')) return undefined;
      const person = await account.profile(jid);
      return {
        _id: person.jid,
        username: person.phone !== '' ? person.phone : person.jid.split('@')[0],
        ...(person.name !== '' ? { name: person.name } : {}),
        ...(person.about !== '' ? { bio: person.about } : {}),
      };
    },
    searchPeople: async (query) => (await account.search(query)).map((person) => ({
      id: person.jid, name: person.name || fallbackName(person.jid),
      detail: person.jid.endsWith('@g.us') ? labels.group : fallbackName(person.jid),
    })),
    setTyping: (rid, active) => {
      const now = Date.now();
      if (active && typingSent?.rid === rid && now - typingSent.at < TYPING_REPEAT_MS) return;
      if (!active && typingSent?.rid !== rid) return;
      typingSent = active ? { rid, at: now } : null;
      void account.command({ type: 'typing', chat: rid, text: active ? 'composing' : 'paused' }).catch(() => {});
    },
  };
}
