import { useSyncExternalStore } from 'react';
import { AppState } from 'react-native';

function subscribe(listener: () => void): () => void {
  const subscription = AppState.addEventListener('change', listener);
  return () => subscription.remove();
}

const inFront = () => AppState.currentState === 'active';

/** Whether the app is in front: its screens keep running behind when an account receives in the background. */
export function useAppInFront(): boolean {
  return useSyncExternalStore(subscribe, inFront, inFront);
}
