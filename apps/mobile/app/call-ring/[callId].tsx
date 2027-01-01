/**
 * "Accept" on a ringing call notification posted from a Rocket.Chat push
 * (`plugins/with-fcm-deeplink.js`): opens the call screen for the account
 * of the server the push came from. Only the link the native ringer minted
 * opens it (`nonce`, consumed once); a link for another server answers nothing.
 */
import { Redirect, useLocalSearchParams } from 'expo-router';
import { useEffect, useState, useSyncExternalStore } from 'react';

import { callContext } from '../../lib/call.ts';
import { consumeRingNonce } from '../../lib/ringNonce.ts';
import { serviceUrl } from '../../lib/roomLinks.ts';
import { VoiceNative } from '../../modules/voice/index.ts';
import { useSession } from '../../ui/session.tsx';
import { teamsCaller, teamsRings } from '../../ui/teamsRings.ts';
import { useSync } from '../../ui/sync.tsx';

const native = VoiceNative;
const nativeNonce = native ? (value: string) => native.consumeRingNonce(value) : undefined;

export default function AnswerCall() {
  const { callId, rid, host, nonce } = useLocalSearchParams<{ callId: string; rid?: string; host?: string; nonce?: string }>();
  const { state } = useSession();
  const sync = useSync();
  const [minted, setMinted] = useState<boolean | null>(null);
  useEffect(() => {
    let live = true;
    void consumeRingNonce(nonce, nativeNonce).then((ok) => { if (live) setMinted(ok); });
    return () => { live = false; };
  }, [nonce]);
  const teams = typeof callId === 'string' && callId.startsWith('teams-') && rid === undefined && host === undefined;
  useEffect(() => { if (minted === true && typeof callId === 'string' && !teams) void VoiceNative?.dismissRing(`call:${callId}`); }, [minted, callId, teams]);
  if (teams) {
    if (minted === null) return null;
    return minted ? <AnswerTeams key={callId} id={callId} /> : <Redirect href="/" />;
  }
  if (minted === false) return <Redirect href="/" />;
  if (minted === null || state.phase === 'starting' || (state.phase === 'connected' && sync.phase !== 'ready' && sync.phase !== 'error')) return null;
  if (state.phase !== 'connected' || typeof callId !== 'string' || typeof rid !== 'string'
    || host === undefined || serviceUrl(host) !== serviceUrl(state.session.baseUrl)) return <Redirect href="/" />;
  return <Redirect href={{ pathname: '/call/[callId]', params: { callId, rid, account: callContext(state.client) } }} />;
}

function AnswerTeams({ id }: { id: string }) {
  const { state, switchServer } = useSession();
  const sync = useSync();
  const ring = useSyncExternalStore(teamsRings.subscribe, teamsRings.read);
  const [failed, setFailed] = useState(false);
  const here = state.phase === 'connected' && state.session.baseUrl === ring?.origin && state.session.userId === ring.user;
  useEffect(() => {
    if (ring?.id !== id || ring.answering) return;
    teamsRings.accept(id);
  }, [id, ring]);
  useEffect(() => {
    if (!ring?.answering || ring.id !== id || here || state.phase === 'starting') return;
    void switchServer(ring.origin, { host: ring.origin, userId: ring.user, rid: ring.rid, instanceId: null, dataEpoch: null, message: null, root: null })
      .then(ok => { if (!ok) setFailed(true); }, () => setFailed(true));
  }, [here, id, ring, state.phase, switchServer]);
  if (failed || ring?.id !== id || (here && sync.phase === 'error')) return <Redirect href="/" />;
  if (!ring.answering || !here || state.phase !== 'connected' || sync.phase !== 'ready'
    || sync.provider.identity.kind !== 'teams' || sync.provider.identity.origin !== ring.origin || sync.provider.identity.accountId !== ring.user) return null;
  return <Redirect href={{ pathname: '/call/[callId]', params: {
    callId: ring.callId, rid: ring.rid, account: callContext(state.client), incoming: id, title: teamsCaller(ring).name,
  } }} />;
}
