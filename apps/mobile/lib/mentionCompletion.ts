/**
 * `@xxx` mention autocompletion in the composer.
 *
 * Same architecture as `lib/emojiCompletion.ts`: PURE functions, no React or
 * network, testable under Node. Token detection and ranking live here; the
 * candidate sources (the room's recent authors from the local database, then
 * the people the provider's server finds, `Provider.searchMentions`) and the
 * display live in `ui/mentionCompletion.tsx`.
 *
 * The insertion is plain text `@username `: each provider turns it into its
 * own mention markup on send. Replacing the token reuses `applyCompletion`
 * from `lib/emojiCompletion.ts`.
 */

import { foldName } from '@rocket-vibe/provider-api/mentions';

/**
 * Suggestions start at a bare `@`: unlike emojis, the dictionary is the
 * handful of room authors, not 6000 codes, and showing the list on a bare `@`
 * is the expected Slack/Discord behaviour.
 */
export const MIN_MENTION_QUERY = 0;
/** The strip scrolls horizontally; beyond this, the ranking has already decided. */
export const MENTION_SUGGESTION_LIMIT = 12;

/**
 * A mention candidate: the exact `username` (what gets inserted and what
 * serves for the avatar), its server `_id` when known (`null` for the
 * special mentions), its display name when the server gave one, and whether
 * the server found it (`remote`): a server matches on fields the app never
 * sees (an email, a surname), so its answers are kept even when neither the
 * username nor the name contains the query.
 */
export type MentionCandidate = { username: string; uid: string | null; name?: string | null; remote?: boolean };

/**
 * Rocket.Chat special mentions. Suggested after people at equal match
 * quality: `@a` must first show the room's Alices, with `@all` right behind.
 */
export const SPECIAL_MENTIONS: readonly string[] = ['all', 'here'];

/**
 * Character set of a one-word mention: letters (accents included, a Teams or
 * Slack name being typed), digits, `.`, `_` and `-`. A character outside this
 * set closes the token: typing `@alice hello` must not keep the strip open on
 * the query `alice hello`.
 */
const VALID_USERNAME = /^[\p{L}\p{M}\p{N}._-]*$/u;
/**
 * A Unicode letter or digit, accents included. The `@` opens a token only if
 * it starts a word: in the middle of `name@domain` (an email address), it does
 * not trigger.
 */
const LETTER_OR_DIGIT = /[\p{L}\p{N}]/u;

/**
 * The `@xxx` token being typed just before the cursor, or `null`.
 *
 * Same guards as `detectEmojiToken`: the `@` must open a word (start of the
 * field, or preceded by a character that is neither letter nor digit), and the
 * query must stay within a username's character set.
 */
export function detectMentionToken(
  text: string,
  cursor: number,
  multiWord = false,
): { start: number; query: string } | null {
  const c = Math.max(0, Math.min(cursor, text.length));
  const before = text.slice(0, c);
  const atSign = before.lastIndexOf('@');
  if (atSign === -1) return null;
  // `charAt` returns '' out of bounds: no index guard needed.
  if (atSign > 0 && LETTER_OR_DIGIT.test(before.charAt(atSign - 1))) return null;
  const query = before.slice(atSign + 1);
  const valid = multiWord ? /^[\p{L}\p{M}\p{N}.'’_-]+(?: [\p{L}\p{M}\p{N}.'’_-]*)*$/u.test(query) || !query : VALID_USERNAME.test(query);
  if (!valid || query.length < MIN_MENTION_QUERY) return null;
  return { start: atSign, query: query.toLowerCase() };
}

/**
 * The candidates matching `query`, from most to least relevant.
 *
 * Order: exact match, then prefix, then substring; at equal quality a person
 * comes before a special mention, then the candidates' ARRIVAL order breaks
 * ties: the caller supplies them from most recently active to oldest, and that
 * recency is a better signal than the alphabet.
 *
 * Empty query (bare `@`): all candidates in arrival order, then the special
 * mentions.
 */
export function completeMention(
  query: string,
  candidates: readonly MentionCandidate[],
  limit = MENTION_SUGGESTION_LIMIT,
  specials: readonly string[] = SPECIAL_MENTIONS,
  specialsFirst = false,
): MentionCandidate[] {
  const q = foldName(query);

  const kept: { c: MentionCandidate; rank: number; order: number }[] = [];
  const seen = new Set<string>();
  const quality = (text: string): number | null => {
    const folded = foldName(text);
    if (q === '') return 2;
    if (folded === q) return 0;
    if (folded.startsWith(q) || folded.split(/[\s._-]+/).some((word) => word.startsWith(q))) return 1;
    return folded.includes(q) ? 2 : null;
  };
  const add = (c: MentionCandidate, special: boolean): void => {
    const key = c.username.toLowerCase();
    if (seen.has(key)) return;
    const scores = [quality(c.username), c.name ? quality(c.name) : null].filter((x): x is number => x !== null);
    const match = scores.length > 0 ? Math.min(...scores) : c.remote ? 3 : null;
    if (match === null) return;
    seen.add(key);
    kept.push({ c, rank: special && specialsFirst ? -1 : match * 2 + (special ? 1 : 0), order: kept.length });
  };

  for (const c of candidates) add(c, false);
  for (const name of specials) add({ username: name, uid: null }, true);

  // A STABLE sort is required (arrival order breaks ties): guaranteed by
  // ECMAScript since ES2019, but `order` makes it explicit and engine-independent.
  kept.sort((a, b) => a.rank - b.rank || a.order - b.order);
  return kept.slice(0, limit).map((x) => x.c);
}
