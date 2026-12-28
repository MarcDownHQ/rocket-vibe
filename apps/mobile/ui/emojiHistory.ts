import * as SecureStore from 'expo-secure-store';
import { useSyncExternalStore } from 'react';
import type { Session } from '../lib/auth.ts';
import type { SuggestionEmoji } from '../lib/emojiCompletion.ts';
import { EMOJI_RECENTS_KEY, EMOJI_TONE_KEY } from '../lib/storageKeys.ts';
import { foldAccount } from './homeSections.ts';
import { readRecents, withRecent } from './emojiChoices.ts';

function read(key: string) {
  try {
    return SecureStore.getItem(key);
  } catch {
    return null;
  }
}

let recents = readRecents(read(EMOJI_RECENTS_KEY));
let tone = Number(read(EMOJI_TONE_KEY)) || 0;
const listeners = new Set<() => void>();
function subscribe(fn: () => void) {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}
let writing = Promise.resolve();
function save(key: string, value: string) {
  writing = writing.then(() => SecureStore.setItemAsync(key, value)).catch(() => {});
  for (const changed of listeners) changed();
}

export function setTone(value: number) {
  tone = value;
  save(EMOJI_TONE_KEY, String(value));
}

const keyOf = (session: Session) => foldAccount(session.baseUrl, session.userId);
export function rememberEmoji(session: Session, item: SuggestionEmoji) {
  const key = keyOf(session);
  recents = new Map(recents).set(key, withRecent(recents.get(key) ?? [], item));
  save(EMOJI_RECENTS_KEY, JSON.stringify(Object.fromEntries(recents)));
}

export function forgetEmoji(session: Session) {
  const next = new Map(recents);
  if (!next.delete(keyOf(session))) return;
  recents = next;
  save(EMOJI_RECENTS_KEY, JSON.stringify(Object.fromEntries(recents)));
}

const empty: SuggestionEmoji[] = [];
export function useEmojiHistory(session?: Session) {
  const history = useSyncExternalStore(subscribe, () => recents);
  const selected = useSyncExternalStore(subscribe, () => tone);
  return { recent: (session && history.get(keyOf(session))) ?? empty, tone: selected };
}
