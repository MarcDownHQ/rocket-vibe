import { getShareExtensionKey } from 'expo-share-intent';

import { allowedSystemPath } from '../lib/systemLinks.ts';
import { isKchatRedirect } from '../providers/mattermost/kchatOAuth.ts';

/**
 * iOS: the share extension reopens the app with `rocketvibe://dataUrl=<key>`,
 * which `ShareGuard` (app/_layout.tsx) reads; the kChat sign-in redirect is
 * read by the login screen. Room links are routed, an old `salon/` one
 * rewritten; a ring's answer link only with its nonce. Nothing else.
 */
export function redirectSystemPath({ path }: { path: string | null; initial: boolean }): string | null {
  let shareKey: string | null = null;
  try { shareKey = getShareExtensionKey(); } catch { shareKey = null; }
  try {
    return allowedSystemPath(path, shareKey, isKchatRedirect);
  } catch {
    return null;
  }
}
