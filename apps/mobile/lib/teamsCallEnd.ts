export function teamsRequestFailure(error: unknown): string {
  const status = error && typeof error === 'object' && 'status' in error ? error.status : null;
  switch (status) {
    case 403: return 'not_allowed';
    case 404: case 410: return 'not_found';
    case 408: case 504: return 'timed_out';
    case 0: return 'connection_lost';
  }
  switch (error instanceof Error && error.message) {
    case 'call_not_running': return 'not_found';
    case 'no_offer': return 'timed_out';
    case 'voice_unavailable': return 'voice_unavailable';
    default: return 'connect_failed';
  }
}

export function teamsCallEnd(reason: string | null | undefined, room: string | undefined, join: boolean) {
  if (reason === 'client_initiated') return null;
  const label: 'call.joinAgain' | 'call.callAgain' = join ? 'call.joinAgain' : 'call.callAgain';
  const retry = !room || room.startsWith('teams-ring:') ? null : { room, label };
  return { reason: reason || 'connect_failed', retry };
}

export function teamsRetryTarget(room: string, title: string) {
  return { title, callId: room, rid: room, placing: true, incoming: undefined, membership: undefined };
}
