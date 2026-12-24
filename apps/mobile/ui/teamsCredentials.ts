/**
 * Microsoft rotates a Teams account's refresh token: the newest one replaces the
 * stored one, as long as that account is still the one stored for its server.
 * A module of its own, for code that runs without the session screens.
 */
import { setTeamsCredentialSink } from '@rocket-vibe/provider-teams/auth';

import { readSession, saveSession } from '../lib/sessionStore.ts';

setTeamsCredentialSink((rotated) => {
  void readSession(rotated.baseUrl).then((stored) => {
    if (stored?.kind === 'teams' && stored.userId === rotated.userId) return saveSession(rotated);
  }).catch(() => {});
});
