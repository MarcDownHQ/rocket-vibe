/**
 * Rings a call started in a direct room of a Rocket.Chat or kChat server
 * (`lib/callRing.ts`), app-wide, with the voice card and ringtone. Accept
 * opens the call screen, Decline tells the server; a tap outside or Back
 * leaves it ringing. On Rocket.Chat the push rings it while the app is not in front
 * (`plugins/with-fcm-deeplink.js`); kChat sends none, so the app rings it
 * itself as long as it runs. Mounted once, in `_layout`.
 */
import { useRouter } from 'expo-router';
import { and, eq } from 'drizzle-orm';
import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { AppState, Platform } from 'react-native';

import { rooms } from '../db/schema.ts';
import { callContext, conferenceCheck, declineConference } from '../lib/call.ts';
import { CallRinger } from '../lib/callRing.ts';
import { VoiceNative } from '../modules/voice/index.ts';
import { useSession } from './session.tsx';
import { useSync } from './sync.tsx';
import { answerWaiting, teamsCaller, teamsRings } from './teamsRings.ts';
import { useColors } from './theme.ts';
import { IncomingCallPrompt } from './voice.tsx';

export function CallRingHost() {
  const c = useColors();
  const router = useRouter();
  const sync = useSync();
  const { state } = useSession();
  const live = sync.phase === 'ready' && state.phase === 'connected' && sync.provider.callSignal !== undefined;
  const provider = live ? sync.provider : null;
  const teams = provider?.identity.kind === 'teams' ? provider : null;
  const ddp = live ? sync.ddp : null;
  const base = live ? sync.base : null;
  const client = live ? state.client : null;
  const me = live ? state.session.userId : null;
  const ringer = useMemo(() => {
    if (base === null || client === null || me === null) return null;
    return new CallRinger({
      me,
      now: Date.now,
      directPeer: async (rid) => {
        const [room] = await base.select({ peer: rooms.dmOtherUid, name: rooms.displayName })
          .from(rooms).where(and(eq(rooms.rid, rid), eq(rooms.type, 'd'))).limit(1);
        return room?.peer ? { uid: room.peer, name: room.name } : null;
      },
      check: callId => conferenceCheck(client, callId),
      schedule: (run, ms) => { const timer = setTimeout(run, ms); return () => clearTimeout(timer); },
    });
  }, [base, client, me]);
  useEffect(() => {
    if (provider === null || ddp === null || ringer === null) return;
    const detach = ddp.onEvent((event) => {
      if (teams) return teamsRings.receive(teams, event);
      const signal = provider.callSignal?.(event);
      if (signal) void ringer.signal(signal);
    });
    return () => { detach(); ringer.stop(); };
  }, [provider, ddp, ringer, teams]);
  const subscribe = useCallback((listener: () => void) => ringer?.subscribe(listener) ?? (() => {}), [ringer]);
  const incoming = useSyncExternalStore(subscribe, () => ringer?.ringing ?? null);
  const [active, setActive] = useState(AppState.currentState === 'active');
  useEffect(() => {
    const listener = AppState.addEventListener('change', next => setActive(next === 'active'));
    return () => listener.remove();
  }, []);
  useEffect(() => {
    if (!teams) return;
    const update = () => teamsRings.foreground(Platform.OS !== 'android' || AppState.currentState === 'active' ? teams : null);
    update();
    const listener = AppState.addEventListener('change', update);
    return () => {
      listener.remove();
      if (Platform.OS !== 'android') teamsRings.forget(teams);
      teamsRings.foreground(null);
    };
  }, [teams]);
  const prompt = useSyncExternalStore(teamsRings.subscribe, teamsRings.prompt);
  const ring = teams && active && prompt?.origin === teams.identity.origin && prompt.user === teams.identity.accountId ? prompt : null;
  const shown = ring ?? (incoming !== null && (active || provider?.identity.kind !== 'rocketchat') ? incoming : null);
  useEffect(() => {
    if (!shown || !VoiceNative) return;
    if (!ring) void VoiceNative.dismissRing(`call:${shown.callId}`);
    void VoiceNative.ringtone(true);
    return () => { void VoiceNative?.ringtone(false); };
  }, [shown, ring]);
  if (!shown || client === null || ringer === null) return null;
  const caller = client.kind === 'teams' ? teamsCaller(shown) : { name: shown.callerName ?? '', label: undefined };
  return (
    <IncomingCallPrompt c={c} client={client} callerId={shown.callerId} caller={caller.name} label={caller.label} waiting={!!ring?.replacing} declineOnly={shown.declineOnly}
      onAccept={() => {
        if (ring?.replacing) return answerWaiting(ring.id);
        if (ring && !teamsRings.accept(ring.id)) return;
        ringer.stop();
        router.push({ pathname: '/call/[callId]', params: { callId: shown.callId, rid: shown.rid, account: callContext(client), incoming: ring?.id, ...(ring ? { title: caller.name } : {}) } });
      }}
      onDecline={() => {
        if (ring) return teamsRings.decline(ring.id);
        ringer.stop();
        void declineConference(client, shown.callId).catch(() => {});
      }} />
  );
}
