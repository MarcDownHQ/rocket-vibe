/**
 * Who a Slack user or bot id is. Messages, reactions and DMs name people by
 * id only, while the app's rows carry usernames. The translator is
 * synchronous: every caller that feeds it runs `ensure` first.
 */

import { rememberSlackAvatar } from './avatars.ts';
import { glyphOf } from './emojis.ts';
import type { SlackClient } from './client.ts';
import { record, SlackError } from './client.ts';

/** `status`: the profile's status emoji as a glyph, and when it ends (seconds; 0 never). */
export type SlackUser = { id: string; username: string; displayName: string | null; avatar: string | null; status?: { glyph: string; until: number } | null };

/** What messages name by id only: people, bots, user groups, and files of other organisations. */
export type SlackNames = { users: Iterable<string>; bots?: Iterable<string>; groups?: Iterable<string>; files?: Iterable<string> };

const CONCURRENCY = 3;

function str(value: unknown): string | null {
  return typeof value === 'string' && value !== '' ? value : null;
}

export function toSlackUser(raw: Record<string, unknown>): SlackUser | null {
  const id = str(raw.id);
  const username = str(raw.name);
  if (id === null || !/^[UWB][A-Z0-9]+$/.test(id) || username === null) return null;
  const profile = typeof raw.profile === 'object' && raw.profile !== null ? (raw.profile as Record<string, unknown>) : {};
  const avatar = str(profile.image_72);
  const info = Array.isArray(profile.status_emoji_display_info) ? (profile.status_emoji_display_info[0] as Record<string, unknown> | undefined) : undefined;
  const points = str(info?.unicode);
  const given = points !== null && /^[0-9a-f]+(-[0-9a-f]+)*$/i.test(points)
    ? String.fromCodePoint(...points.split('-').map((p) => parseInt(p, 16)))
    : null;
  const shortcode = str(profile.status_emoji);
  const glyph = given ?? (shortcode === null ? null : glyphOf(shortcode));
  const until = typeof profile.status_expiration === 'number' ? profile.status_expiration : 0;
  return {
    id,
    username,
    displayName: str(profile.display_name) ?? str(profile.real_name) ?? str(raw.real_name),
    avatar: avatar !== null && avatar.startsWith('https://') ? avatar : null,
    status: glyph === null ? null : { glyph, until },
  };
}

/** Someone `users.list` names who can be written to, with the lowercase text a
 *  search matches (username, display and real names). Bots, Slackbot and
 *  deactivated accounts are left out. */
export function slackPerson(raw: Record<string, unknown>): { user: SlackUser; names: string } | null {
  if (raw.deleted === true || raw.is_bot === true || raw.id === 'USLACKBOT') return null;
  const user = toSlackUser(raw);
  if (user === null) return null;
  const profile = record(raw.profile);
  const names = [user.username, str(profile.display_name), str(profile.real_name), str(raw.real_name)]
    .filter((part): part is string => part !== null)
    .join(' ')
    .toLowerCase();
  return { user, names };
}

const PEOPLE_PAGES = 50;
const USER_ID = /^[UW][A-Z0-9]+$/, BOT_ID = /^B[A-Z0-9]+$/, GROUP_ID = /^S[A-Z0-9]+$/, FILE_ID = /^F[A-Z0-9]+$/;

/** Slack answered, and will answer the same again: neither the network nor a rate limit. */
const refused = (error: unknown): boolean =>
  error instanceof SlackError && (error.code === 'invalid_response' || (error.status === 200 && !error.rejectsSession && error.code !== 'ratelimited'));

export class SlackDirectory {
  readonly aliases = new Map<string,string>();
  private readonly client: SlackClient;
  private readonly baseUrl: string;
  private readonly byId = new Map<string, SlackUser>();
  private readonly byUsername = new Map<string, SlackUser>();
  private readonly bots = new Map<string, string>();
  /** The workspace's user groups, read when a message first names one. */
  private groups = new Map<string, { handle: string | null; members: ReadonlySet<unknown> }>();
  private groupsRead: Promise<void> | null = null;
  /** Files other organisations share, by id: a message carries only a stub of them. */
  private readonly files = new Map<string, Record<string, unknown>>();
  /** Ids Slack says do not exist: asked once per session. */
  private readonly unknown = new Set<string>();
  private readonly listeners = new Set<() => void>();
  private names: ReadonlyMap<string, string> | null = null;
  private notifying = false;
  private inFlight: Promise<void> = Promise.resolve();
  /** Ids queued on `inFlight`, not answered yet. */
  private readonly pending = new Set<string>();
  /** The workspace's people for a search, read once per session: id and the text matched. */
  private people: Promise<{ id: string; names: string; stranger: boolean }[]> | null = null;

  constructor(client: SlackClient, baseUrl: string) {
    this.client = client;
    this.baseUrl = baseUrl;
  }

  remember(user: SlackUser): void {
    const old = this.byId.get(user.id);
    if (old && old.username !== user.username && this.byUsername.get(old.username)?.id === user.id) this.byUsername.delete(old.username);
    this.byId.set(user.id, user);
    this.byUsername.set(user.username, user);
    rememberSlackAvatar(this.baseUrl, user.id, user.username, user.avatar);
    this.changed();
  }

  user(id: string): SlackUser | null {
    return this.byId.get(id) ?? null;
  }

  username(id: string): string | null {
    return this.byId.get(id)?.username ?? null;
  }

  displayName(id: string): string | null {
    const user = this.byId.get(id);
    return user === undefined ? null : (user.displayName ?? user.username);
  }

  /** A known person's id by username, for an outgoing mention. */
  idOfUsername(username: string): string | null {
    return this.byUsername.get(username)?.id ?? null;
  }

  nameOfUsername(username: string): string | null {
    const user = this.byUsername.get(username);
    return user === undefined ? null : (user.displayName ?? user.username);
  }

  /**
   * People whose username or name holds the query, case-insensitively, `me`
   * left out, at most `limit`. The first search reads the workspace's people
   * (`users.list`, every page); a failed read is tried again next time.
   */
  async searchPeople(query: string, me: string, limit = 20, mentions = false): Promise<SlackUser[]> {
    this.people ??= this.client.pages('users.list', { limit: 200 }, 'members', PEOPLE_PAGES).then((members) =>
      members.flatMap((raw) => {
        const found = slackPerson(raw);
        if (found === null) return [];
        this.remember(found.user);
        return [{ id: found.user.id, names: found.names, stranger: raw.is_stranger === true }];
      }),
    );
    let people: { id: string; names: string; stranger: boolean }[];
    try {
      people = await this.people;
    } catch (error) {
      this.people = null;
      throw error;
    }
    const q = query.trim().replace(/^@+/, '').toLowerCase();
    return people
      .filter((p) => p.id !== me && (mentions || !p.stranger) && p.names.includes(q))
      .flatMap((p) => this.byId.get(p.id) ?? [])
      .slice(0, limit);
  }

  bot(id: string): string | null {
    return this.bots.get(id) ?? null;
  }

  /** A user group's handle, without its `@`. */
  group(id: string): string | null {
    return this.groups.get(id)?.handle ?? null;
  }

  inGroup(id: string, user: string): boolean {
    return this.groups.get(id)?.members.has(user) === true;
  }

  /** The groups changed: read again at the next message that names one. */
  forgetGroups(): void {
    this.groups.clear();
    for (const id of [...this.unknown]) if (GROUP_ID.test(id)) this.unknown.delete(id);
  }

  /** What `files.info` said of a file. */
  file(id: string): Record<string, unknown> | null {
    return this.files.get(id) ?? null;
  }

  /** Status emojis by user id, those still running. */
  statusEmojis(now = Date.now()): ReadonlyMap<string, string> {
    return new Map([...this.byId.values()].flatMap((u) =>
      u.status != null && (u.status.until <= 0 || u.status.until * 1000 > now) ? [[u.id, u.status.glyph] as const] : []));
  }

  displayNames(): ReadonlyMap<string, string> {
    this.names ??= new Map([...this.byId.values()].flatMap((u) => (u.displayName === null ? [] : [[u.id, u.displayName] as const])));
    return this.names;
  }

  onChange(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  }

  private changed(): void {
    this.names = null;
    if (this.notifying) return;
    this.notifying = true;
    queueMicrotask(() => {
      this.notifying = false;
      for (const listener of [...this.listeners]) listener();
    });
  }

  ensure(users: Iterable<string>): Promise<void> {
    return this.resolve({ users });
  }

  /**
   * Fetches what is not known yet, a few at a time, chained behind any running
   * fetch. Ids all known already resolve at once, without waiting for the
   * chain. A failure leaves them unknown: rows show the id instead.
   */
  resolve({ users, bots = [], groups = [], files = [] }: SlackNames): Promise<void> {
    const missing = (ids: Iterable<string>, shape: RegExp, known: ReadonlyMap<string, unknown>) =>
      [...new Set(ids)].filter((id) => shape.test(id) && !known.has(id) && !this.unknown.has(id));
    const wanted = [
      ...missing(users, USER_ID, this.byId).map((id) => ({ id, read: () => (this.byId.has(id) ? null : this.fetchUser(id)) })),
      ...missing(bots, BOT_ID, this.bots).map((id) => ({ id, read: () => (this.bots.has(id) ? null : this.fetchBot(id)) })),
      ...missing(groups, GROUP_ID, this.groups).map((id) => ({ id, read: () => (this.groups.has(id) || this.unknown.has(id) ? null : this.fetchGroups(id)) })),
      ...missing(files, FILE_ID, this.files).map((id) => ({ id, read: () => (this.files.has(id) ? null : this.fetchFile(id)) })),
    ];
    if (wanted.length === 0) return Promise.resolve();
    const jobs = wanted.filter(({ id }) => !this.pending.has(id));
    if (jobs.length === 0) return this.inFlight;
    for (const { id } of jobs) this.pending.add(id);
    this.inFlight = this.inFlight.then(async () => {
      let next = 0;
      const worker = async (): Promise<void> => {
        while (next < jobs.length) await jobs[next++]!.read();
      };
      try {
        await Promise.all(Array.from({ length: Math.min(CONCURRENCY, jobs.length) }, worker));
      } finally {
        for (const { id } of jobs) this.pending.delete(id);
      }
    });
    return this.inFlight;
  }

  /** The whole of `usergroups.list`, Slack answering for no single group. */
  private async fetchGroups(id: string): Promise<void> {
    this.groupsRead ??= this.readGroups().finally(() => (this.groupsRead = null));
    try {
      await this.groupsRead;
      if (!this.groups.has(id)) this.unknown.add(id);
    } catch (error) {
      if (refused(error)) this.unknown.add(id);
    }
  }

  private async readGroups(): Promise<void> {
    const { usergroups } = await this.client.call('usergroups.list', { include_users: true });
    this.groups = new Map((Array.isArray(usergroups) ? usergroups : []).map(record).map((g) =>
      [String(g.id), { handle: str(g.handle), members: new Set(Array.isArray(g.users) ? g.users : []) }] as const));
    this.changed();
  }

  /** One Slack will not show is asked once. */
  private async fetchFile(id: string): Promise<void> {
    try {
      this.files.set(id, record((await this.client.call('files.info', { file: id })).file));
    } catch (error) {
      if (refused(error)) this.unknown.add(id);
    }
  }

  private async fetchUser(id: string): Promise<void> {
    try {
      const user = toSlackUser(record((await this.client.call('users.info', { user: id })).user));
      if (user !== null) this.remember(user);
      else this.unknown.add(id);
    } catch (error) {
      if (error instanceof SlackError && error.code === 'user_not_found') this.unknown.add(id);
    }
  }

  private async fetchBot(id: string): Promise<void> {
    try {
      const name = str(record((await this.client.call('bots.info', { bot: id })).bot).name);
      if (name !== null) {
        this.bots.set(id, name);
        this.changed();
      } else this.unknown.add(id);
    } catch (error) {
      if (error instanceof SlackError && error.code === 'bot_not_found') this.unknown.add(id);
    }
  }
}
