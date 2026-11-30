/**
 * The sentence for a refused room creation (`app/new-room.tsx`), as a key
 * translated at display time, so this stays loadable under Node. Vibez
 * names its refusal `permission_denied`; Rocket.Chat answers 403 to
 * `channels.create` and `error-not-allowed` to `groups.create` without the
 * right (read in the 8.5 bundle), and refuses a taken or malformed name with
 * its own types (probed on 8.5.1).
 */

import type { TranslationKey } from '../ui/messages.ts'; // type-only import, like lib/profilePreload.ts

const roomLimits: Record<string, TranslationKey> = {
  room_rate_limited: 'roomLimits.createRateLimited',
  member_rate_limited: 'roomLimits.addRateLimited',
  membership_limit: 'roomLimits.mine',
  member_membership_limit: 'roomLimits.theirs',
};

/** The Vibez server's refusals of a room or membership past its per-account limits. */
export function roomLimitRefusal(e: unknown): TranslationKey | null {
  const code = typeof e === 'object' && e !== null ? (e as { code?: unknown }).code : undefined;
  return typeof code === 'string' && Object.hasOwn(roomLimits, code) ? roomLimits[code] : null;
}

export function creationRefusal(e: unknown): TranslationKey {
  const refusal = typeof e === 'object' && e !== null ? (e as { code?: unknown; status?: unknown; errorType?: unknown }) : null;
  const limit = roomLimitRefusal(e);
  if (limit !== null) return limit;
  if (refusal?.code === 'permission_denied' || refusal?.status === 403 || refusal?.errorType === 'error-not-allowed') {
    return 'newRoom.forbidden';
  }
  if (refusal?.errorType === 'error-duplicate-channel-name') return 'newRoom.nameTaken';
  if (refusal?.errorType === 'error-invalid-room-name') return 'newRoom.nameInvalid';
  return 'newRoom.failed';
}
