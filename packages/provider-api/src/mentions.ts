/** Someone a server finds for an `@query`: `username` is inserted after `@`. */
export type MentionPerson = { username: string; name?: string | null; uid: string | null };

/** How many people a server is asked for at most. */
export const MENTION_SEARCH_LIMIT = 20;

/** Case and diacritics folded: `Jérôme` and `jerome` compare equal. */
export function foldName(text: string): string {
  return text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
}

/** Whether `query` (already folded or not) occurs in the username or the name. */
export function mentionMatches(person: { username: string; name?: string | null }, query: string): boolean {
  const q = foldName(query);
  return q === '' || foldName(person.username).includes(q) || (person.name != null && foldName(person.name).includes(q));
}

/**
 * A mention of several people at once whose name can hold spaces (Teams'
 * teams, channels and whole chats), as a message's text keeps it: the name
 * between two word joiners, which nothing shows.
 */
export const GROUP_MENTION = /@\u2060([^\u2060\n]+)\u2060/g;

export function groupMention(name: string): string {
  return `@\u2060${name}\u2060`;
}
