/**
 * What the system may open in the app (`app/+native-intent.tsx`). Any web page
 * or app can fire a `rocketvibe://` link, so only room links come from outside;
 * a ring's answer link also needs the nonce the native ringer minted, which its
 * route consumes (`lib/ringNonce.ts`). Everything else stays where it is, or
 * opens the home screen when it starts the app.
 */
import { systemRoomPath } from './roomLinks.ts';
import { withEnglishRoomPath } from './roomLink.ts';
import { isRingNonce } from './ringNonce.ts';

const RING = /^rocketvibe:\/\/(call-ring|voice-ring)\/[A-Za-z0-9_%:-]{1,256}\?/;

export function allowedSystemPath(path: string | null, shareKey: string | null, isKchatRedirect: (path: string) => boolean): string | null {
  if (path === null) return null;
  if (shareKey !== null && path.includes(`dataUrl=${shareKey}`)) return null;
  if (isKchatRedirect(path)) return null;
  const english = withEnglishRoomPath(path);
  if (/^rocketvibe:\/\/(salon|room)(\/|\?|$)/i.test(english)) return systemRoomPath(english);
  if (!RING.test(path)) return null;
  try {
    const nonces = new URL(path).searchParams.getAll('nonce');
    return nonces.length === 1 && isRingNonce(nonces[0]) ? path : null;
  } catch {
    return null;
  }
}

export function systemPathAt(path: string | null, initial: boolean, shareKey: string | null, isKchatRedirect: (path: string) => boolean): string | null {
  let allowed: string | null = null;
  try { allowed = allowedSystemPath(path, shareKey, isKchatRedirect); } catch { allowed = null; }
  return allowed ?? (initial ? '/' : null);
}
