/**
 * "Hold music" (Settings > Voice): device-wide, on until turned off, read
 * synchronously so a call that starts already knows it. Same pattern as
 * `ui/serverRailSetting.ts`.
 */

import * as SecureStore from 'expo-secure-store';
import { useSyncExternalStore } from 'react';

const KEY = 'voice-hold-music';

function read(): boolean {
  try {
    return SecureStore.getItem(KEY) !== '0';
  } catch {
    return true;
  }
}

let on = read();
const listeners = new Set<() => void>();

export function holdMusicOn(): boolean {
  return on;
}

export function setHoldMusic(value: boolean): void {
  on = value;
  const write = value ? SecureStore.deleteItemAsync(KEY) : SecureStore.setItemAsync(KEY, '0');
  void write.catch(() => {});
  for (const e of listeners) e();
}

export function subscribeHoldMusic(cb: () => void): () => void {
  listeners.add(cb);
  return () => {
    listeners.delete(cb);
  };
}

export function useHoldMusic(): boolean {
  return useSyncExternalStore(subscribeHoldMusic, holdMusicOn);
}
