/**
 * "Accept" on a ringing call notification posted from a Rocket.Chat push
 * (`plugins/with-fcm-deeplink.js`): opens the call screen for the account
 * of the server the push came from. Only the link the native ringer minted
 * opens it (`nonce`, consumed once); a link for another server answers nothing.
 */
import { Redirect, useLocalSearchParams } from 'expo-router';
import { useEffect, useState } from 'react';

import { callContext } from '../../lib/call.ts';
import { consumeRingNonce } from '../../lib/ringNonce.ts';
import { serviceUrl } from '../../lib/roomLinks.ts';
import { VoiceNative } from '../../modules/voice/index.ts';
import { useSession } from '../../ui/session.tsx';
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
  useEffect(() => { if (minted === true && typeof callId === 'string') void VoiceNative?.dismissRing(`call:${callId}`); }, [minted, callId]);
  if (minted === false) return <Redirect href="/" />;
  if (minted === null || state.phase === 'starting' || (state.phase === 'connected' && sync.phase !== 'ready' && sync.phase !== 'error')) return null;
  if (state.phase !== 'connected' || typeof callId !== 'string' || typeof rid !== 'string'
    || host === undefined || serviceUrl(host) !== serviceUrl(state.session.baseUrl)) return <Redirect href="/" />;
  return <Redirect href={{ pathname: '/call/[callId]', params: { callId, rid, account: callContext(state.client) } }} />;
}
