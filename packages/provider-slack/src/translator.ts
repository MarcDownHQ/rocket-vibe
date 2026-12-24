/**
 * Slack documents to the app's neutral rows. A message's id is
 * `<channel>:<ts>` with `ts` Slack's exact decimal string; milliseconds are
 * for display and order only. Slack's messages do not carry their channel:
 * every reader stamps it on as `channel` before translating.
 */

import type { DdpEvent } from '@rocket-vibe/provider-api/ddp';
import type { LocalMessage, LocalRoom, LocalSubscription } from '@rocket-vibe/provider-api/rows';
import type { Translation, Translator } from '@rocket-vibe/provider-api/provider';
import { isTimestamp, timestampMs } from './client.ts';
import type { SlackDirectory, SlackNames } from './directory.ts';
import { blocksBody, isGifHost, named, unescape } from './blocks.ts';
import { reactionCode, replaceSlackEmojis } from './emojis.ts';

export { isGifHost };

/** The live envelopes `SlackLive` produces and this translator decodes. */
export const SLACK_MESSAGE = 'slack:message';
export const SLACK_MESSAGE_DELETED = 'slack:message-deleted';
export const SLACK_ROOM = 'slack:room';
/** A room I left, or that was archived or deleted: off the list, as the roster has it. */
export const SLACK_LEFT = 'slack:left';
export const SLACK_SUBSCRIPTION = 'slack:subscription';
export const SLACK_AVATAR = 'slack:avatar';
export const SLACK_QUIET = 'slack:quiet';
/** A message saved for later or no longer (`{id, on}`): only its `starred` column moves. */
export const SLACK_STARRED = 'slack:starred';

type Doc = Record<string, unknown>;

/** A conversation and, when read, its `client.counts` entry and newest message (`null`: none). */
export type SlackRoomDoc = { channel: Doc; counts?: Doc | null; lastMessage?: Doc | null };
export type SlackSubscriptionDoc = { channel: Doc; counts: Doc | null };

const SYSTEM: Record<string, { type: string; param: (raw: Doc, author: string | null) => string }> = {
  channel_join: { type: 'uj', param: (_r, a) => a ?? '' },
  group_join: { type: 'uj', param: (_r, a) => a ?? '' },
  channel_leave: { type: 'ul', param: (_r, a) => a ?? '' },
  group_leave: { type: 'ul', param: (_r, a) => a ?? '' },
  channel_topic: { type: 'room_changed_topic', param: (r) => str(r.topic) ?? '' },
  group_topic: { type: 'room_changed_topic', param: (r) => str(r.topic) ?? '' },
  channel_purpose: { type: 'room_changed_description', param: (r) => str(r.purpose) ?? '' },
  group_purpose: { type: 'room_changed_description', param: (r) => str(r.purpose) ?? '' },
};
/** Never shown: Slack's own edit and deletion envelopes, and removed messages. */
const SKIPPED = new Set(['tombstone', 'message_deleted', 'message_changed', 'message_replied']);

/** A message that was deleted while its thread goes on: Slack keeps its place. */
export const isTombstone = (message: Doc): boolean => message.subtype === 'tombstone';

const ARRIVALS = new Set<unknown>(['channel_join', 'channel_leave', 'group_join', 'group_leave']);
/** A join or a leave: shown, and never unread. */
export const isArrival = (message: Doc): boolean => ARRIVALS.has(message.subtype);

/**
 * The rooms I muted, from `users.prefs.get`: the word its notification
 * preferences have on a room, else the older list of ids; null when it tells
 * neither.
 */
export function mutedRooms(prefs: unknown): Set<string> | null {
  const doc = record(prefs);
  let own: unknown = doc?.all_notifications_prefs;
  try {
    if (typeof own === 'string') own = JSON.parse(own);
  } catch {
    own = null;
  }
  const rooms = record(record(own)?.channels);
  const listed = doc?.muted_channels;
  if (rooms === null && listed === undefined) return null;
  const muted = new Set(typeof listed === 'string' ? listed.split(',').filter((id) => id !== '') : []);
  for (const [rid, room] of Object.entries(rooms ?? {})) {
    const on = record(room)?.muted;
    if (on === true) muted.add(rid);
    else if (on === false) muted.delete(rid);
  }
  return muted;
}

export function messageId(channel: string, ts: string): string {
  return `${channel}:${ts}`;
}

/** `<channel>:<ts>` back into its parts, or null when it is not a Slack id. */
export function parseMessageId(id: string): { channel: string; ts: string } | null {
  const at = id.indexOf(':');
  if (at <= 0) return null;
  const channel = id.slice(0, at), ts = id.slice(at + 1);
  return /^[CDG][A-Z0-9]+$/.test(channel) && isTimestamp(ts) ? { channel, ts } : null;
}

export function roomType(channel: Doc): 'c' | 'p' | 'd' {
  return channel.is_im === true || channel.is_mpim === true ? 'd' : channel.is_private === true ? 'p' : 'c';
}

/** The usernames a group DM's name lists (`mpdm-a--b--c-1`). */
export function mpimUsernames(name: string): string[] {
  const match = /^mpdm-(.+)-\d+$/.exec(name);
  return match === null ? [] : match[1]!.split('--').filter((n) => n !== '');
}

export type Resolver = {
  aliases?: ReadonlyMap<string,string>;
  username(id: string): string | null;
  roomName(id: string): string | null;
  /** A user group's handle, without its `@`. */
  groupName(id: string): string | null;
};

/**
 * Slack's mrkdwn into the app's markdown. Code spans and blocks are left as
 * they are; everything else has its mentions, links, bold and strike
 * rewritten. Slack's three HTML entities are decoded last, code included.
 */
export function mrkdwnToMarkdown(input: string, resolve: Resolver): string {
  const parts = input.split(/(```[\s\S]*?```|`[^`\n]+`)/);
  return unescape(parts.map((part, i) => (i % 2 === 1 ? part : replaceSlackEmojis(prose(part, resolve), resolve.aliases))).join(''));
}

function prose(text: string, resolve: Resolver): string {
  const tokens: string[] = [];
  const held = text.replace(/<([^<>\n]+)>/g, (_m, inner: string) => {
    tokens.push(reference(inner, resolve));
    return `${tokens.length - 1}`;
  });
  const formatted = held
    .replace(/(^|[^\w*])\*(?=\S)([^*\n]*?\S)\*(?![\w*])/g, '$1**$2**')
    .replace(/(^|[^\w~])~(?=\S)([^~\n]*?\S)~(?![\w~])/g, '$1~~$2~~');
  return formatted.replace(/(\d+)/g, (_m, n: string) => tokens[Number(n)]!);
}

function reference(inner: string, resolve: Resolver): string {
  const bar = inner.indexOf('|');
  const target = bar < 0 ? inner : inner.slice(0, bar);
  const label = bar < 0 ? null : inner.slice(bar + 1);
  if (target.startsWith('@')) {
    const id = target.slice(1);
    return `@${resolve.username(id) ?? label?.replace(/^@/, '') ?? id}`;
  }
  if (target.startsWith('#')) {
    const id = target.slice(1);
    return `#${label || resolve.roomName(id) || id}`;
  }
  if (target.startsWith('!')) {
    const command = target.slice(1);
    if (command === 'here') return '@here';
    if (command === 'channel' || command === 'everyone') return '@all';
    if (command.startsWith('subteam^')) {
      const id = command.slice(8);
      return `@${(label || resolve.groupName(id) || id).replace(/^@/, '')}`;
    }
    return label ?? command;
  }
  const url = target.replace(/\)/g, '%29');
  return label === null || label === '' ? url : `[${label.replace(/[[\]]/g, '\\$&')}](${url})`;
}

/**
 * The app's markdown into Slack's mrkdwn, for what is sent. Code spans and
 * blocks keep their text; known `@usernames` become `<@id>` and `@all` /
 * `@here` Slack's broadcasts. Slack's three entities are escaped first, code
 * included, so a typed `<` never opens a Slack reference.
 */
export function markdownToMrkdwn(input: string, idOf: (username: string) => string | null): string {
  const parts = input.split(/(```[\s\S]*?```|`[^`\n]+`)/);
  return parts.map((part, i) => (i % 2 === 1 ? escapeEntities(part) : outgoing(part, idOf))).join('');
}

function escapeEntities(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/** A Slack user id, as an incoming mention of someone the directory did not name is written. */
const SLACK_USER_ID = /^[UW](?=[A-Z0-9]*\d)[A-Z0-9]{8,}$/;

function outgoing(text: string, idOf: (username: string) => string | null): string {
  const tokens: string[] = [];
  const hold = (value: string) => {
    tokens.push(value);
    return `\u0000${tokens.length - 1}\u0000`;
  };
  return escapeEntities(text)
    .replace(/\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)/g, (_m, label: string, url: string) => hold(`<${url}|${label.replace(/\|/g, '/')}>`))
    .replace(/(^|[^\w@])@([\w.-]+)/g, (m, before: string, raw: string) => {
      const name = raw.replace(/[.-]+$/, ''), tail = raw.slice(name.length);
      if (name === '') return m;
      if (name === 'all' || name === 'channel' || name === 'everyone') return before + hold('<!channel>') + tail;
      if (name === 'here') return before + hold('<!here>') + tail;
      const id = idOf(name) ?? (SLACK_USER_ID.test(name) ? name : null);
      return id === null ? m : before + hold(`<@${id}>`) + tail;
    })
    .replace(/\*\*(?=\S)([^*\n]*?\S)\*\*/g, (_m, inner: string) => `\u0001${inner}\u0001`)
    .replace(/(^|[^\w*])\*(?=\S)([^*\n]*?\S)\*(?![\w*])/g, '$1_$2_')
    .replace(/\u0001/g, '*')
    .replace(/~~(?=\S)([^~\n]*?\S)~~/g, '~$1~')
    .replace(/\u0000(\d+)\u0000/g, (_m, n: string) => tokens[Number(n)]!);
}

/**
 * A huddle's message (`huddle_thread`) as the call message kChat's calls also
 * become: running, a `videoconf` whose call id is the huddle's Slack page
 * (huddles have no API to join: the call opens it in the browser); over, a
 * `videoconf-ended` carrying its length in seconds, when known. The end
 * arrives as an edit of the same message.
 */
export function huddleCall(raw: Doc, channel: string): { type: string; param: string; callId: string | null } | null {
  if (raw.subtype !== 'huddle_thread') return null;
  const room = record(raw.room) ?? {};
  const seconds = (key: string): number | null => {
    const value = typeof room[key] === 'string' ? Number(room[key]) : room[key];
    return typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : null;
  };
  const start = seconds('date_start'), end = seconds('date_end');
  if (room.has_ended === true || end !== null) {
    return { type: 'videoconf-ended', param: start !== null && end !== null && end >= start ? String(end - start) : '', callId: null };
  }
  const team = str(raw.team);
  return { type: 'videoconf', param: '', callId: team === null ? null : huddleUrl(team, channel) };
}

/**
 * The page of Slack's web app that starts or joins a room's huddle in the
 * browser itself. The `huddle/<team>/<channel>` link Slack gives only offers
 * to launch its desktop app.
 */
export function huddleUrl(team: string, channel: string): string | null {
  if (!/^T[A-Z0-9]+$/.test(team) || !/^[A-Z0-9]+$/.test(channel)) return null;
  return `https://app.slack.com/client/${team}/${channel}?open=start_huddle`;
}

/** A huddle's page as `huddleUrl` builds it, a stored `huddle/` link included; any other Slack page as is, anything else refused. */
export function huddlePage(link: string): string | null {
  if (!slackWeb(link)) return null;
  const parts = new URL(link).pathname.split('/').filter((p) => p !== '');
  return parts.length === 3 && parts[0] === 'huddle' ? huddleUrl(parts[1]!, parts[2]!) : link;
}

/** The channel whose huddle a call id names: the room's page or a `huddle/<team>/<channel>` link. */
export function huddleChannel(callId: string): string | null {
  const page = huddlePage(callId);
  if (page === null) return null;
  const parts = page.split(/[?#]/)[0]!.replace(/^https:\/\/[^/]+\//, '').split('/');
  return parts.length === 3 && parts[0] === 'client' && parts[2] !== '' ? parts[2]! : null;
}

/** `rooms.join`'s `call.free_willy`: the meeting's media placement and this attendee's join token. */
export function huddleMedia(body: Doc): { signalingUrl: string; audioHost: string; attendeeId: string; joinToken: string; origin: string } | null {
  const willy = record(record(body.call)?.free_willy);
  const placement = record(record(willy?.meeting)?.MediaPlacement);
  const attendee = record(willy?.attendee);
  const text = (value: unknown) => (typeof value === 'string' && value !== '' ? value : null);
  const signalingUrl = text(placement?.SignalingUrl);
  const audioHost = text(placement?.AudioHostUrl);
  const attendeeId = text(attendee?.AttendeeId);
  const joinToken = text(attendee?.JoinToken);
  if (signalingUrl === null || audioHost === null || attendeeId === null || joinToken === null) return null;
  return { signalingUrl, audioHost, attendeeId, joinToken, origin: 'https://app.slack.com' };
}

/** The Slack user behind a huddle attendee's external id (`<team>-<huddle>-<user>`, then `-<device>` with `multidevice`). */
export function huddlePerson(externalId: string): string {
  return externalId.split('-')[2] ?? externalId;
}

/** An `https` page of Slack's own web app, the only kind a huddle opens. */
export function slackWeb(link: string): boolean {
  try {
    const url = new URL(link);
    // React Native's URL polyfill keeps a backslash in the host, which browsers read as a slash.
    return !link.includes('\\') && url.protocol === 'https:' && !url.username && !url.password && !url.port
      && /^([a-z0-9-]+\.)*slack\.com$/.test(url.hostname.toLowerCase());
  } catch {
    return false;
  }
}

export class SlackTranslator implements Translator {
  private readonly directory: SlackDirectory;
  private readonly myId: string;
  private readonly resolver: Resolver;
  /** The messages I saved for later, kept by `SlackSaved`: Slack's messages do not say it. */
  private readonly saved: ReadonlySet<string>;
  /** The rooms I muted in Slack: they count their mentions only. */
  private readonly muted: ReadonlySet<string>;

  constructor(directory: SlackDirectory, myId: string, roomNames: ReadonlyMap<string, string> = new Map(), saved: ReadonlySet<string> = new Set(), muted: ReadonlySet<string> = new Set()) {
    this.directory = directory;
    this.myId = myId;
    this.saved = saved;
    this.muted = muted;
    this.resolver = { aliases: directory.aliases, username: (id) => directory.username(id), roomName: (id) => roomNames.get(id) ?? null, groupName: (id) => directory.group(id) };
  }

  translateEvent(event: DdpEvent): Translation {
    const doc = record(event.args[0]);
    switch (event.collection) {
      case SLACK_MESSAGE: {
        const message = doc === null ? null : this.toMessage(doc);
        return message === null ? { kind: 'ignore' } : { kind: 'change', change: { type: 'message', doc: message } };
      }
      case SLACK_MESSAGE_DELETED: {
        const channel = str(doc?.channel);
        const ts = doc?.ts;
        return channel === null || !isTimestamp(ts) ? { kind: 'ignore' } : { kind: 'change', change: { type: 'message-deleted', id: messageId(channel, ts) } };
      }
      case SLACK_ROOM: {
        const room = doc === null ? null : this.toRoom(doc);
        return room === null ? { kind: 'ignore' } : { kind: 'change', change: { type: 'room', doc: room } };
      }
      case SLACK_LEFT: {
        const rid = str(doc?.channel);
        return rid === null ? { kind: 'ignore' } : { kind: 'change', change: { type: 'subscription-deleted-by-sub', subId: rid } };
      }
      case SLACK_SUBSCRIPTION: {
        const subscription = doc === null ? null : this.toSubscription(doc);
        return subscription === null ? { kind: 'ignore' } : { kind: 'change', change: { type: 'subscription', doc: subscription } };
      }
      case SLACK_AVATAR: {
        const username = str(doc?.username);
        const etag = str(doc?.etag);
        return username === null || etag === null ? { kind: 'ignore' } : { kind: 'change', change: { type: 'avatar', username, rid: null, etag } };
      }
      case SLACK_STARRED: {
        const id = str(doc?.id);
        return id === null ? { kind: 'ignore' } : { kind: 'change', change: { type: 'message-starred', id, starred: this.starredColumn(doc?.on === true) } };
      }
      case SLACK_QUIET:
        return { kind: 'silence' };
      default:
        return { kind: 'ignore' };
    }
  }

  toMessage(raw: Doc): LocalMessage | null {
    const channel = str(raw.channel);
    const ts = raw.ts;
    if (channel === null || !isTimestamp(ts)) return null;
    const subtype = str(raw.subtype) ?? '';
    if (raw.hidden === true || SKIPPED.has(subtype)) return null;
    const ms = timestampMs(ts);
    const userId = str(raw.user);
    const botId = str(raw.bot_id);
    const authorId = userId ?? botId ?? '';
    const authorName = userId !== null
      ? (this.directory.username(userId) ?? str(record(raw.user_profile)?.name) ?? userId)
      : (botId !== null ? this.directory.bot(botId) : null) ?? str(raw.username) ?? botId;
    const system = SYSTEM[subtype];
    const huddle = huddleCall(raw, channel);
    const threadTs = isTimestamp(raw.thread_ts) ? raw.thread_ts : null;
    const reply = threadTs !== null && threadTs !== ts;
    const editedTs = record(raw.edited)?.ts;
    const editedAt = isTimestamp(editedTs) ? timestampMs(editedTs) : null;
    const id = messageId(channel, ts);
    return {
      id,
      rid: channel,
      text: huddle !== null ? huddle.param : system !== undefined ? system.param(raw, authorName) : this.body(raw),
      ts: ms,
      authorId,
      authorName,
      systemType: huddle?.type ?? system?.type ?? null,
      threadId: reply ? messageId(channel, threadTs) : null,
      threadCount: reply ? 0 : num(raw.reply_count),
      threadLast: !reply && isTimestamp(raw.latest_reply) ? timestampMs(raw.latest_reply) : null,
      threadShown: reply && subtype === 'thread_broadcast',
      editedAt,
      md: null,
      attachments: joinAttachments(slackFiles(raw.files, (id) => this.directory.file(id)), gifs(raw), cards(raw.attachments, (text) => mrkdwnToMarkdown(text, this.resolver))),
      reactions: this.reactions(raw.reactions),
      urls: null,
      callId: huddle?.callId ?? null,
      encryptedRaw: null,
      pinned: Array.isArray(raw.pinned_to) && raw.pinned_to.includes(channel),
      starred: this.starredColumn(this.saved.has(id)),
      updatedAt: editedAt ?? ms,
    };
  }

  toRoom(raw: Doc): LocalRoom | null {
    const doc = raw as SlackRoomDoc;
    const channel = record(doc.channel);
    const rid = str(channel?.id);
    if (channel === null || rid === null) return null;
    const type = roomType(channel);
    const other = channel.is_im === true ? str(channel.user) : null;
    const otherName = other === null ? null : this.directory.username(other);
    const last = record(doc.lastMessage);
    const lastMessage = last === null ? null : this.toMessage({ ...last, channel: rid });
    const latest = latestMs(doc.counts);
    const updated = typeof channel.updated === 'number' && channel.updated > 0 ? channel.updated : num(channel.created) * 1000;
    return {
      rid,
      type,
      name: other !== null ? (otherName ?? other) : str(channel.name),
      displayName: this.label(channel, other),
      encrypted: false,
      readOnly: false,
      dmOtherUid: other,
      dmOtherUsername: otherName,
      lastMessage: lastMessage?.systemType === null ? (lastMessage.text || firstTitle(lastMessage.attachments)) : null,
      lastMessageType: lastMessage?.systemType ?? null,
      lastMessageTs: Math.max(lastMessage?.ts ?? 0, latest ?? 0) || null,
      keepPreview: doc.lastMessage === undefined,
      avatarEtag: null,
      updatedAt: Math.max(updated, latest ?? 0, lastMessage?.ts ?? 0),
    };
  }

  toSubscription(raw: Doc): LocalSubscription | null {
    const doc = raw as SlackSubscriptionDoc;
    const channel = record(doc.channel);
    const rid = str(channel?.id);
    if (channel === null || rid === null) return null;
    const counts = record(doc.counts);
    const mentions = num(counts?.mention_count);
    const muted = this.muted.has(rid);
    const alert = muted ? mentions > 0 : counts?.has_unreads === true;
    const lastSeen = isTimestamp(counts?.last_read) ? timestampMs(counts.last_read) : 0;
    return {
      rid,
      subId: rid,
      unread: alert ? Math.max(1, mentions) : 0,
      mentions,
      groupMentions: 0,
      alert,
      open: channel.is_user_deleted !== true && (channel.is_im !== true || channel.is_open !== false || alert),
      favorite: false,
      lastSeen: lastSeen > 0 ? lastSeen : null,
      e2eKey: null,
      e2eKeyId: null,
      roles: null,
      groupId: null,
      groupName: null,
      groupRank: null,
      updatedAt: Math.max(lastSeen, latestMs(counts) ?? 0),
    };
  }

  /** A save is mine alone: the column holds my id or nothing. */
  private starredColumn(on: boolean): string | null {
    return on ? JSON.stringify([this.myId]) : null;
  }

  private label(channel: Doc, other: string | null): string | null {
    if (other !== null) return this.directory.displayName(other) ?? other;
    const name = str(channel.name);
    if (channel.is_mpim !== true || name === null) return name;
    const me = this.directory.username(this.myId);
    const people = mpimUsernames(name).filter((u) => u !== me).map((u) => this.directory.nameOfUsername(u) ?? u);
    return people.length > 0 ? people.join(', ') : name;
  }

  private body(raw: Doc): string {
    return blocksBody(raw, str(raw.text) ?? '', (text) => mrkdwnToMarkdown(text, this.resolver));
  }

  private reactions(raw: unknown): string | null {
    if (!Array.isArray(raw) || raw.length === 0) return null;
    const grouped: Record<string, { usernames: string[] }> = {};
    for (const item of raw) {
      const reaction = record(item);
      const name = str(reaction?.name);
      if (reaction === null || name === null || !Array.isArray(reaction.users)) continue;
      const users = reaction.users.flatMap((id) => (typeof id === 'string' ? [this.directory.username(id) ?? id] : []));
      if (users.length === 0) continue;
      // Two Slack names of one glyph (`+1`, `thumbsup`) are one chip.
      const key = `:${reactionCode(this.directory.aliases.get(name) ?? name)}:`;
      grouped[key] = { usernames: [...(grouped[key]?.usernames ?? []), ...users] };
    }
    return Object.keys(grouped).length === 0 ? null : JSON.stringify(grouped);
  }

  /** What a batch of messages names by id only: what `SlackDirectory.resolve` needs first. */
  static names(messages: readonly Doc[]): SlackNames {
    const users = new Set<string>(), bots = new Set<string>(), groups = new Set<string>(), files = new Set<string>();
    for (const m of messages) {
      if (typeof m.user === 'string') users.add(m.user);
      if (typeof m.bot_id === 'string' && typeof m.user !== 'string') bots.add(m.bot_id);
      const found = named(m.text, m.blocks, m.attachments);
      for (const id of found.users) users.add(id);
      for (const id of found.groups) groups.add(id);
      for (const file of Array.isArray(m.files) ? m.files : []) {
        const id = stubId(record(file));
        if (id !== null) files.add(id);
      }
      if (Array.isArray(m.reactions)) {
        for (const r of m.reactions) {
          const list = record(r)?.users;
          if (Array.isArray(list)) for (const id of list) if (typeof id === 'string') users.add(id);
        }
      }
    }
    return { users: [...users], bots: [...bots], groups: [...groups], files: [...files] };
  }
}

function latestMs(counts: unknown): number | null {
  const latest = record(counts)?.latest;
  return isTimestamp(latest) ? timestampMs(latest) : null;
}

/** Where Slack serves files to a session: its `d` cookie authenticates them, as it does the API. */
export const SLACK_FILES = 'https://files.slack.com';

const fileLink = (value: unknown): string | null => {
  const link = str(value);
  return link !== null && link.startsWith(`${SLACK_FILES}/`) ? link : null;
};

/**
 * A message's files, in the attachment shape Rocket.Chat's files already
 * render: images from their largest thumbnail (a GIF's static ones never),
 * video and audio played from the file itself. A file of another service is a
 * card to its page, and so is the name of one Slack would not give; deleted
 * files are left out.
 */
export function slackFiles(raw: unknown, known: (id: string) => Doc | null = () => null): string | null {
  if (!Array.isArray(raw)) return null;
  const out = raw.flatMap((item) => {
    const shared = record(item);
    const stub = stubId(shared);
    const file = (stub === null ? null : known(stub)) ?? shared;
    if (file === null || file.mode === 'tombstone' || file.mode === 'hidden_by_limit') return [];
    const card: Doc = { title: str(file.title) ?? str(file.name) ?? 'Shared file' };
    if (file.mode === 'external') {
      const page = str(file.url_private);
      if (page?.startsWith('https://')) card.title_link = page;
      return [card];
    }
    const link = fileLink(file.url_private);
    if (link === null) return stubId(file) === null ? [] : [card];
    const mime = str(file.mimetype) ?? 'application/octet-stream';
    const size = num(file.size);
    const a: Doc = { title: str(file.name) ?? str(file.title) ?? str(file.id) ?? 'file', title_link: fileLink(file.url_private_download) ?? link, type: 'file', size };
    if (mime.startsWith('image/')) {
      const thumb = mime === 'image/gif'
        ? fileLink(file.thumb_480_gif) ?? fileLink(file.thumb_360_gif)
        : fileLink(file.thumb_720) ?? fileLink(file.thumb_480) ?? fileLink(file.thumb_360);
      a.image_url = thumb ?? link;
      a.image_type = mime;
      a.image_size = size;
      const width = num(file.original_w), height = num(file.original_h);
      if (width > 0 && height > 0) a.image_dimensions = { width, height };
    } else if (mime.startsWith('video/')) {
      a.video_url = link;
      a.video_type = mime;
      a.video_size = size;
    } else if (mime.startsWith('audio/')) {
      a.audio_url = link;
      a.audio_type = mime;
      a.audio_size = size;
    }
    return [a];
  });
  return out.length === 0 ? null : JSON.stringify(out);
}

/** The id of a file Slack only names: one shared from another organisation, read apart with `files.info`. */
function stubId(file: Doc | null): string | null {
  return file?.file_access === 'check_file_info' ? str(file.id) : null;
}

const imageBlocks = (message: Doc | null): Doc[] =>
  (Array.isArray(message?.blocks) ? message.blocks : []).flatMap((b) => {
    const block = record(b);
    return block?.type === 'image' ? [block] : [];
  });

/** The GIFs a message's legacy attachments and image blocks show, in the attachment shape of an image from elsewhere. */
function gifs(raw: Doc): string | null {
  const legacy: Doc[] = (Array.isArray(raw.attachments) ? raw.attachments : []).flatMap((item: unknown) => {
    const a = record(item);
    return a === null ? [] : [a];
  });
  const out = new Map<string, Doc>();
  for (const source of [...legacy, ...imageBlocks(raw), ...legacy.flatMap((a) => imageBlocks(a))]) {
    const url = source.image_url;
    if (typeof url !== 'string' || !isGifHost(url) || out.has(url)) continue;
    const gif: Doc = { title: str(source.title) ?? str(record(source.title)?.text) ?? 'GIF', title_link: url, image_url: url };
    if (/\.gif(?:[?#]|$)/i.test(url)) gif.image_type = 'image/gif';
    const alt = str(source.alt_text);
    if (alt !== null) gif.image_alt = alt;
    const width = num(source.image_width), height = num(source.image_height);
    if (width > 0 && height > 0) gif.image_dimensions = { width, height };
    out.set(url, gif);
  }
  return out.size === 0 ? null : JSON.stringify([...out.values()]);
}

function joinAttachments(...parts: (string | null)[]): string | null {
  const present = parts.filter((part) => part !== null);
  if (present.length < 2) return present[0] ?? null;
  return JSON.stringify(present.flatMap((part) => JSON.parse(part) as unknown[]));
}

function firstTitle(attachments: string | null): string | null {
  if (attachments === null) return null;
  const first = (JSON.parse(attachments) as Doc[])[0];
  return str(first?.title) ?? str(first?.text);
}

/** A card's colour as the clients read it: Slack also sends bare hex and three names. */
function cardColor(raw: unknown): string | null {
  const named: Doc = { good: '#2eb886', warning: '#daa038', danger: '#a30200' };
  const color = typeof raw === 'string' ? named[raw] ?? raw : null;
  const hex = typeof color === 'string' ? /^#?([0-9a-f]{6})$/i.exec(color)?.[1] : undefined;
  return hex === undefined ? null : `#${hex}`;
}

/**
 * Legacy message attachments, in the card shape Rocket.Chat's attachments
 * already render. One that shows a GIF keeps only what the image does not
 * say, and `fallback` stands in only for an attachment with nothing else to
 * show: on an image it reads "370x208px image".
 */
function cards(raw: unknown, markdown: (text: string) => string): string | null {
  if (!Array.isArray(raw)) return null;
  const out = raw.flatMap((item) => {
    const a = record(item);
    if (a === null) return [];
    const gif = isGifHost(a.image_url);
    const card: Doc = {};
    if (a.author_name !== undefined) card.author_name = a.author_name;
    if (Array.isArray(a.fields)) {
      card.fields = a.fields.map((item: unknown) => {
        const field = record(item);
        return field !== null && typeof field.value === 'string' ? { ...field, value: markdown(field.value) } : item;
      });
    }
    if (!gif && a.title !== undefined) card.title = a.title;
    if (!gif && typeof a.title_link === 'string' && a.title_link.startsWith('https://')) card.title_link = a.title_link;
    const bare = str(a.title) === null && str(a.image_url) === null && imageBlocks(a).length === 0;
    const body = blocksBody(a, str(a.text) ?? str(a.pretext) ?? '', markdown);
    const text = body === '' && bare ? markdown(str(a.fallback) ?? '') : body;
    if (text !== '') card.text = text;
    if (Object.keys(card).length === 0) return [];
    const color = cardColor(a.color);
    if (color !== null) card.color = color;
    return [card];
  });
  return out.length === 0 ? null : JSON.stringify(out);
}

function record(value: unknown): Doc | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Doc) : null;
}

function str(value: unknown): string | null {
  return typeof value === 'string' && value !== '' ? value : null;
}

function num(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}
