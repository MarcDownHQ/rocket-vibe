/**
 * Mention autocompletion in the composer: the candidate source and the
 * suggestion strip. The cursor/insertion mechanics are already carried by
 * `useEmojiCompletion` (shared cursor) and `applyCompletion`; here we only
 * detect the `@xxx` token (`lib/mentionCompletion.ts`), rank the candidates
 * and show them.
 *
 * CANDIDATES: the authors of the messages already stored for this room, most
 * recently active first, at once; then, 300 ms after the typing pauses, the
 * people the provider's server finds for the query (`Provider.searchMentions`:
 * room members, then the directory), after them. A room's recent authors
 * leave out everyone who has not written lately, which a long member list
 * makes the usual case. The provider's group mentions (`mentionSpecials`)
 * come last.
 *
 * The insertion is `@username ` as plain text: each provider turns it into its
 * own mention markup on send.
 */

import { desc, eq, isNotNull, and } from 'drizzle-orm';
import { useCoalescedLiveQuery } from './liveQuery.ts';
import { useEffect, useMemo, useRef, useState } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';

import type { LocalDatabase } from '../db/client.ts';
import { messages } from '../db/schema.ts';
import type { MentionPerson } from '@rocket-vibe/provider-api/mentions';
import {
  SPECIAL_MENTIONS,
  completeMention,
  detectMentionToken,
  type MentionCandidate,
} from '../lib/mentionCompletion.ts';
import type { RestClient } from '../lib/rest.ts';
import { avatarUrl } from '../lib/upload.ts';
import { useAvatarEtags } from './identities.tsx';
import { AvatarTile } from './kit.tsx';
import { type Colors, LIST_PRESS_DELAY } from './theme.ts';
import { Tappable } from './tappable.tsx';
import { Icon } from './icon.tsx';

/**
 * Enough rows to cover all active authors of a busy room, few enough for the
 * reactive query to stay cheap on every incoming message.
 */
const MESSAGES_WINDOW = 400;

/**
 * The room's recent authors, deduplicated by username, most recent first.
 *
 * `useCoalescedLiveQuery`: the list follows the database, so a newcomer who
 * writes becomes suggestible at once. System messages keep their author
 * (someone who "joined the channel" is indeed a member); only authors without
 * a username (`authorName` null: undecryptable encrypted messages) are
 * excluded by the SQL clause.
 */
export function useMentionCandidates(base: LocalDatabase, rid: string): MentionCandidate[] {
  const { data: rows } = useCoalescedLiveQuery(
    base
      .select({ username: messages.authorName, uid: messages.authorId })
      .from(messages)
      .where(and(eq(messages.rid, rid), isNotNull(messages.authorName)))
      .orderBy(desc(messages.ts))
      .limit(MESSAGES_WINDOW),
    [rid],
  );

  return useMemo(() => {
    const seen = new Set<string>();
    const candidates: MentionCandidate[] = [];
    for (const l of rows ?? []) {
      // `isNotNull` in SQL guarantees the username; the guard reassures the typing.
      if (l.username === null || seen.has(l.username)) continue;
      seen.add(l.username);
      candidates.push({ username: l.username, uid: l.uid });
    }
    return candidates;
  }, [rows]);
}

const SERVER_DELAY_MS = 300;

type ServerAnswer = { search: unknown; query: string; items: MentionCandidate[] };

/** Asks the server for `query` once the typing pauses, each answer kept for the search it came from. */
function useServerSearch(
  search: ((query: string) => Promise<MentionPerson[]>) | undefined,
  query: string | null,
  onFound: (answer: ServerAnswer) => void,
): void {
  const cache = useRef<{ search: unknown; answers: Map<string, MentionCandidate[]> }>({ search: undefined, answers: new Map() });
  useEffect(() => {
    if (search === undefined || query === null) return;
    if (cache.current.search !== search) cache.current = { search, answers: new Map() };
    const answers = cache.current.answers;
    let live = true;
    const timer = setTimeout(() => {
      const known = answers.get(query);
      const pending = known
        ? Promise.resolve(known)
        : search(query).then(
            (people) => {
              const items = people.map((p) => ({ username: p.username, uid: p.uid, name: p.name ?? null, remote: true }));
              answers.set(query, items);
              return items;
            },
            () => [] as MentionCandidate[],
          );
      void pending.then((items) => {
        if (live) onFound({ search, query, items });
      });
    }, answers.has(query) ? 0 : SERVER_DELAY_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [search, query, onFound]);
}

export function MentionCompletionBanner({
  text,
  cursor,
  candidates,
  search,
  specials = SPECIAL_MENTIONS,
  specialsFirst = false,
  client,
  c,
  onPick,
}: {
  text: string;
  cursor: number;
  candidates: readonly MentionCandidate[];
  /** The provider's server search for this room (`Provider.searchMentions`), when it has one. */
  search?: (query: string) => Promise<MentionPerson[]>;
  specials?: readonly string[];
  /** The group mentions before the people (Teams' `Everyone`). */
  specialsFirst?: boolean;
  client: RestClient;
  c: Colors;
  /** Receives the text to insert (`@username`) and the detected token's `start`. */
  onPick: (insertion: string, start: number) => void;
}) {
  const etags = useAvatarEtags();
  const [answer, setAnswer] = useState<ServerAnswer | null>(null);
  const server = answer !== null && answer.search === search ? answer : null;
  const token = useMemo(
    () => detectMentionToken(text, cursor, [...candidates, ...(server?.items ?? [])].some((p) => p.username.includes(' '))),
    [text, cursor, candidates, server],
  );
  const asked = token === null || (token.query === '' && candidates.length > 0) ? null : token.query;
  useServerSearch(search, asked, setAnswer);
  const result = useMemo(() => {
    if (token === null) return null;
    const remote = server !== null && server.query === token.query ? server.items : [];
    const suggestions = completeMention(token.query, [...candidates, ...remote], undefined, specials, specialsFirst);
    if (suggestions.length === 0) return null;
    return { start: token.start, items: suggestions };
  }, [token, candidates, server, specials, specialsFirst]);

  if (result === null) return null;

  return (
    <ScrollView
      horizontal
      // VITAL: without it, the first touch blurs the field and the suggestion
      // is lost (same lesson as the emoji strip).
      keyboardShouldPersistTaps="always"
      showsHorizontalScrollIndicator={false}
      style={[styles.strip, { backgroundColor: c.card, borderTopColor: c.border }]}
      contentContainerStyle={styles.content}
    >
      {result.items.map(({ username, uid, name }) => (
        <View key={username} style={styles.bulletWrapper}>
          <Tappable
            onPress={() => onPick(`@${username}`, result.start)}
            android_ripple={{ color: c.ripple, borderless: false }}
            unstable_pressDelay={LIST_PRESS_DELAY}
            style={styles.bullet}
            accessibilityLabel={`@${username}`}
          >
            {uid === null ? (
              // Special mention (@all, @here): a group, no photo.
              <Icon name="system-users" size={18} color={c.dimmed} />
            ) : (
              <AvatarTile
                c={c}
                hueKey={username}
                initial={username.charAt(0)}
                size={22}
                radius={7}
                uri={avatarUrl(client, { username, uid, etag: etags.byUsername.get(username) })}
              />
            )}
            <Text style={[styles.name, { color: c.dimmed }]} numberOfLines={1}>
              @{username}
              {name && name !== username ? ` · ${name}` : ''}
            </Text>
          </Tappable>
        </View>
      ))}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  // Same proportions as the emoji strip: both take the same spot above the
  // composer (never at once: the `:` and `@` tokens are exclusive).
  strip: { maxHeight: 44, borderTopWidth: StyleSheet.hairlineWidth },
  content: { alignItems: 'center', paddingHorizontal: 6, gap: 4 },
  // The radius lives on the WRAPPER: only a parent's clip (`overflow`) cuts
  // the ripple into a pill; borderRadius on the Pressable is ignored by the
  // ripple mask under Fabric.
  bulletWrapper: { borderRadius: 999, overflow: 'hidden' },
  bullet: { flexDirection: 'row', alignItems: 'center', gap: 5, paddingHorizontal: 8, paddingVertical: 6 },
  name: { fontSize: 13, maxWidth: 220 },
});
