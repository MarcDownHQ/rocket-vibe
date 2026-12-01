import { getShareExtensionKey } from 'expo-share-intent';

import { systemPathAt } from '../lib/systemLinks.ts';
import { isKchatRedirect } from '../providers/mattermost/kchatOAuth.ts';

/**
 * iOS: the share extension reopens the app with `rocketvibe://dataUrl=<key>`,
 * which `ShareGuard` (app/_layout.tsx) reads; the kChat sign-in redirect is
 * read by the login screen. Room links are routed, an old `salon/` one
 * rewritten; a ring's answer link only with its nonce. Nothing else: a
 * refused link leaves the app where it is, or on the home screen when it
 * starts it (the launcher's own root URL included).
 */
export function redirectSystemPath({ path, initial }: { path: string | null; initial: boolean }): string | null {
  let shareKey: string | null = null;
  try { shareKey = getShareExtensionKey(); } catch { shareKey = null; }
  return systemPathAt(path, initial, shareKey, isKchatRedirect);
}
