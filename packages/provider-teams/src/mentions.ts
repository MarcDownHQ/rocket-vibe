import { MENTION_SEARCH_LIMIT, mentionMatches, type MentionPerson } from '@rocket-vibe/provider-api/mentions';
import type { TeamsClient } from './client.ts';
import { TeamsDirectory, isBot, people, str } from './translate.ts';

type Doc = Record<string, unknown>;

const ROSTER_FRESH_MS = 5 * 60_000;
const PROFILE_BATCH = 50;
const NAMED_AT_MOST = 500;

/** The members of a roster (`GET /v1/threads/<rid>`), me and bots left out. */
export function rosterPeople(roster: unknown, me: string): string[] {
  const rows = (roster as { members?: unknown } | null | undefined)?.members;
  return (Array.isArray(rows) ? rows : []).flatMap((m) => {
    const mri = str(m, 'id');
    return mri && mri !== me && !isBot(mri) ? [mri] : [];
  });
}

/** The members named by the directory whose name holds `query`. */
export function rosterMentions(mris: readonly string[], directory: TeamsDirectory, query: string): MentionPerson[] {
  return mris.flatMap((mri) => {
    const name = directory.name(mri);
    return name !== null && mentionMatches({ username: name }, query) ? [{ username: name, uid: mri }] : [];
  });
}

/**
 * The people an `@query` names in a Teams room: the room's members, named
 * once by their profiles, then the tenant's people as the new-chat picker
 * finds them. Each is remembered in the directory, whose
 * names the outbox turns into Teams' mention markup.
 */
export class TeamsMentionSearch {
  private readonly rosters = new Map<string, { at: number; mris: Promise<string[]> }>();
  private readonly client: TeamsClient;
  private readonly directory: TeamsDirectory;
  private readonly me: string;
  private readonly now: () => number;

  constructor(client: TeamsClient, directory: TeamsDirectory, me: string, now: () => number = () => Date.now()) {
    this.client = client;
    this.directory = directory;
    this.me = me;
    this.now = now;
  }

  async search(rid: string, query: string): Promise<MentionPerson[]> {
    const members = await this.members(rid).catch(() => [] as string[]);
    const found = rosterMentions(members, this.directory, query).slice(0, MENTION_SEARCH_LIMIT);
    if (found.length >= MENTION_SEARCH_LIMIT || query.trim() === '') return found;
    const results = await this.client.searchPeople(query).catch(() => null);
    const known = new Set(found.map((p) => p.uid));
    const others = people(results, this.me).filter((p) => !known.has(p.mri)).map((p) => {
      this.directory.remember(p.mri, p.name);
      return { username: p.name, name: null, uid: p.mri };
    });
    return [...found, ...others].slice(0, MENTION_SEARCH_LIMIT);
  }

  private members(rid: string): Promise<string[]> {
    const held = this.rosters.get(rid);
    if (held && this.now() - held.at < ROSTER_FRESH_MS) return held.mris;
    const mris = this.client.roster(rid).then(async (roster) => {
      const all = rosterPeople(roster, this.me);
      await this.name(all.filter((mri) => this.directory.name(mri) === null).slice(0, NAMED_AT_MOST));
      return all;
    });
    this.rosters.set(rid, { at: this.now(), mris });
    mris.catch(() => this.rosters.delete(rid));
    return mris;
  }

  private async name(mris: readonly string[]): Promise<void> {
    for (let i = 0; i < mris.length; i += PROFILE_BATCH) {
      for (const row of await this.client.profiles(mris.slice(i, i + PROFILE_BATCH)).catch(() => [] as Doc[])) {
        const mri = str(row, 'mri'), name = str(row, 'displayName');
        if (mri && name) this.directory.remember(mri, name);
      }
    }
  }
}
