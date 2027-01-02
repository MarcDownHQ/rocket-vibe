import { AudioModule } from 'expo-audio';
import { Redirect, Stack, useLocalSearchParams, useRouter } from 'expo-router';
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import {
  ActivityIndicator,
  Alert,
  Linking,
  PermissionsAndroid,
  Platform,
  Pressable,
  Switch,
  StyleSheet,
  Text,
  View,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { WebView } from 'react-native-webview';

import { leftHere, type CallProgress, type ExternalCallEngine, type PcmCallEngine } from '@rocket-vibe/provider-api/calls';
import { answerableNative, answerNative, callContext, callGone, callOver, callPersonName, callRoom, callSends, carriesPcm, carryNative, finishConference, joinConference, joinsInRoomNative, nativeChime, nativeJitsi, nativeMattermost, placeNative, signalledHere, startConference } from '../../lib/call.ts';
import { teamsCallEnd, teamsRequestFailure, teamsRetryTarget } from '../../lib/teamsCallEnd.ts';
import { holdActions, holdButton, holdLabel, teamsHold, type CallHold, type ShowHold } from '../../lib/teamsHold.ts';
import { transferResult, type CallTransfer, type SearchPeople, type ShowTransfer } from '../../lib/teamsTransfer.ts';
import { TransferPanel, TransferResult } from '../../ui/teamsTransfer.tsx';
import { CallAttempt } from '../../lib/callAttempt.ts';
import { callLink } from '../../lib/callLink.ts';
import { callShare } from '../../lib/callShare.ts';
import { canStartShare, livePreview, onStage, screenPresenter } from '../../lib/callStage.ts';
import { dismissible } from '../../ui/alerts.ts';
import { sameOrigin, originOf } from '../../lib/origin.ts';
import { VoiceNative, VoiceVideoView, type ExternalMedia, type VoiceSnapshot } from '../../modules/voice/index.ts';
import type { RestClient } from '../../lib/rest.ts';
import { HoldMusic, holdMusic } from '../../lib/holdMusic.ts';
import { holdMusicOn, subscribeHoldMusic } from '../../ui/holdMusicSetting.ts';
import { TILE_GAP, arrangeTiles } from '../../lib/voiceGrid.ts';
import { useT } from '../../ui/i18n.ts';
import { foldAccount } from '../../ui/homeSections.ts';
import type { TranslateFn as T } from '../../ui/messages.ts';
import { ControlButton, ScreenStage, SharingBanner, VoiceTile, type VoiceCard } from '../../ui/voice.tsx';
import { Slider } from '../../ui/slider.tsx';
import { notify } from '../../ui/toast.tsx';
import { Icon } from '../../ui/icon.tsx';
import { useSession } from '../../ui/session.tsx';
import { teamsRings } from '../../ui/teamsRings.ts';
import {useSync} from '../../ui/sync.tsx';
import { type Colors, FONTS, useColors } from '../../ui/theme.ts';

/**
 * Call screen: the Jitsi conference in a full-screen WebView.
 *
 * Jitsi is a web app: we load the private URL returned by the provider (JWT
 * included) rather than embedding the native SDK (peer RN ~0.79 vs 0.86,
 * fragile New Arch). The WebView stays STRICTLY confined to the call:
 * elsewhere it is forbidden (ROADMAP §4.2) and the app renders everything
 * natively.
 *
 * Camera/mic: on `getUserMedia`, `react-native-webview` maps the web request
 * to the Android permissions (`CAMERA`, `RECORD_AUDIO`) and grants them if the
 * app holds them, otherwise triggers the system dialog. We therefore request
 * them UPFRONT (below) so the prompt appears before the call screen, not in
 * the middle of it.
 */

async function requestMicrophone(): Promise<void> {
  if (Platform.OS === 'ios') {
    await AudioModule.requestRecordingPermissionsAsync();
    return;
  }
  if (Platform.OS !== 'android') return;
  try {
    await PermissionsAndroid.request(PermissionsAndroid.PERMISSIONS.RECORD_AUDIO);
  } catch {
    // A refusal shows as a call nobody hears: the system settings can still grant it.
  }
}

async function requestCameraMic(): Promise<void> {
  if (Platform.OS === 'ios') return requestMicrophone();
  if (Platform.OS !== 'android') return;
  try {
    await PermissionsAndroid.requestMultiple([
      PermissionsAndroid.PERMISSIONS.CAMERA,
      PermissionsAndroid.PERMISSIONS.RECORD_AUDIO,
    ]);
  } catch {
    // A refusal does not prevent opening the call: Jitsi will show "no
    // camera", and the WebView will ask again on the first getUserMedia.
  }
}

/**
 * On mobile, `meet.jit.si` shows an "open in the app" interstitial: tapping
 * it tries an `intent://` link to the Jitsi app (not installed) and the
 * WebView fails with `ERR_UNKNOWN_URL_SCHEME`. This Jitsi config flag, passed
 * in the URL hash, removes the interstitial: the conference loads straight
 * in the WebView. A self-hosted Jitsi without deep links ignores it.
 */
function withoutJitsiInterstitial(url: string): string {
  if (url.includes('disableDeepLinking')) return url;
  const flag = 'config.disableDeepLinking=true';
  return url.includes('#') ? `${url}&${flag}` : `${url}#${flag}`;
}

/**
 * User agent of an ORDINARY mobile Chrome, without the "; wv" marker a
 * WebView adds: Jitsi's browser detection (and that of many sites) restricts
 * WebViews identified as such. So we present ourselves as a supported
 * browser.
 */
const UA_MOBILE =
  'Mozilla/5.0 (Linux; Android 14; Pixel) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Mobile Safari/537.36';

/**
 * Scheme + authority of the conference URL: the LOCK of this WebView.
 *
 * The app holds `CAMERA` and `RECORD_AUDIO` during the call (it just asked
 * for them), and `react-native-webview` then answers `onPermissionRequest`
 * WITHOUT a prompt, whatever the page's origin: Android does not let us
 * arbitrate by origin. The only lever left is NAVIGATION. It used to be
 * filtered by scheme only (`^(https?|about|blob|data):`) with an
 * `originWhitelist={['*']}`: any redirect to an arbitrary https was
 * followed, and that page silently opened camera and mic.
 *
 * So we keep only the origin the SERVER designated
 * (`video-conference.join`), plus `about:blank`, which the WebView loads
 * itself between two pages. A conference URL whose origin cannot be read is
 * not loaded at all: that is the right failure.
 *
 * `originOf`/`sameOrigin` come from `lib/origin.ts`: the same primitives as
 * the token guard, with the reason not to use `new URL().origin`.
 */

export default function CallScreen() {
  const c = useColors();
  const { state } = useSession();
  const { callId, title, rid, adhesion, account, incoming, placing } = useLocalSearchParams<{
    callId: string; title?: string; rid?: string; adhesion?: string; account?: string; incoming?: string; placing?: string;
  }>();
  const t = useT();
  // Reached from a logged-in room; a logged-out state (expired session)
  // sends back to login rather than crashing on `client`.
  if (state.phase !== 'connected') return <Redirect href="/login" />;
  const current=callContext(state.client);
  if(account!==undefined&&account!==current)return <Redirect href="/" />;
  const start = state.client.kind === 'teams' && account === current && placing === '1';
  return (
    <Call key={`${current}#${callId}#${rid ?? ''}#${adhesion ?? ''}#${incoming ?? ''}#${start}`}
      c={c} client={state.client} placing={start} incoming={incoming} callId={callId} rid={rid}
      membership={adhesion} title={title ?? t('call.videoCall')} me={state.session.username} self={state.session.userId} />
  );
}

type CallProps = {
  placing: boolean;
  c: Colors;
  client: RestClient;
  callId: string;
  incoming?: string;
  rid?:string;
  membership?:string;
  title: string;
  me: string;
  self: string;
};

function Call(props: CallProps) {
  const [attempt, setAttempt] = useState<{ number: number; target?: ReturnType<typeof teamsRetryTarget> }>({ number: 0 });
  const repeat = (room: string, title: string, switched: boolean) => {
    const target = props.incoming || switched ? teamsRetryTarget(room, title) : attempt.target;
    setAttempt({ number: attempt.number + 1, target });
  };
  return <CallView key={attempt.number} {...props} {...attempt.target} repeat={repeat} />;
}

function CallView({ c, client, callId, incoming, rid, membership, title, me, self, placing, repeat }: CallProps & {
  repeat: (room: string, title: string, switched: boolean) => void;
}) {
  const sync = useSync();
  const answering = incoming && sync.phase === 'ready' ? sync.provider : null;
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const t = useT();
  const [url, setUrl] = useState<string | null>(null);
  // A Jitsi or kMeet call the voice engine carries itself, audio only; the page is the fallback.
  const outgoing = useRef(false);
  const [progress, setProgress] = useState<CallProgress | null>(null);
  const [aloneIn, setAloneIn] = useState<string | null>(null);
  const [held, setHeld] = useState<RemoteHold | null>(null);
  const [localHold, setLocalHold] = useState<CallHold | null>(null);
  const [transfer, setTransfer] = useState<CallTransfer | null>(null);
  const [native, setNative] = useState(false);
  const [replacement, setReplacement] = useState<{ id: string; title: string; room: string } | null>(null);
  const activeId = replacement?.id ?? callId;
  const [replacements] = useState(() => new Set<CallAttempt>());
  // Set once the native join failed: the meeting's page from then on.
  const [pageOnly, setPageOnly] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [teamsLink, setTeamsLink] = useState<string | null>(null);
  const [failureReason, setFailureReason] = useState<string | null>(null);
  // Accepted here just after its caller gave up.
  const [over, setOver] = useState(false);
  // Incremented by "Retry": reruns the loading effect without duplicating its
  // logic in a handler.
  const [attempt, setAttempt] = useState(0);

  // The `join` (provider URL) and the permission request live INSIDE the
  // effect: `setState` only arrives there after an `await`, never synchronously
  // (otherwise render cascades). `call` neutralises a response arriving after
  // unmount, and ends what it opened.
  useEffect(() => {
    const call = new CallAttempt(VoiceNative, callId);
    const release = signalledHere(client) ? callLink.hold() : null;
    let ringingPcm = false;
    let timeout: ReturnType<typeof setTimeout> | undefined;
    const stopPcmRing = () => {
      clearTimeout(timeout);
      if (ringingPcm) void VoiceNative?.ringback(false).catch(() => {});
      ringingPcm = false;
    };
    void (async () => {
      try {
        if (carriesPcm(client)) {
          if (await carriedNatively()) {
            if (call.alive) setNative(true);
          } else if (call.alive) setError(t('call.joinFailed'));
          return;
        }
        if (callId.startsWith('mmcalls:')) {
          if (await joinedPlugin()) {
            if (call.alive) setNative(true);
          } else if (call.alive) setError(t('call.joinFailed'));
          return;
        }
        if (rid !== undefined && (incoming || (client.kind !== 'teams' && answerableNative(client, rid)))) {
          const answered = await answeredNatively(rid);
          if (answered === 'over' && call.alive) setOver(true);
          if (answered === 'yes' && call.alive) setNative(true);
          if (answered !== 'no') return;
          if (incoming) {
            if (call.alive) setFailureReason('voice_unavailable');
            return;
          }
        }
        if (!call.alive) return;
        const external = client.kind === 'slack';
        if (!external) await requestCameraMic();
        const scope = { room: rid, membership, alive: () => call.alive };
        const target = placing && rid ? await startConference(client, rid, scope) : callId;
        if (!call.alive) return;
        const u = await joinConference(client, target, undefined, scope);
        if (!call.alive) return;
        if (external) {
          if (await joinedHuddle()) {
            if (call.alive) setNative(true);
            return;
          }
          if (!call.alive) return;
          await Linking.openURL(u);
          router.back();
        } else if (client.kind === 'teams') {
          setTeamsLink(u);
          if (await placedNatively(u)) {
            if (call.alive) setNative(true);
          } else if (call.alive) setFailureReason(VoiceNative ? 'connect_failed' : 'voice_unavailable');
        } else if (await joinedNatively(u)) {
          if (call.alive) setNative(true);
        } else if (originOf(u) === null) {
          // A conference URL without a readable origin (exotic scheme, truncated
          // response) would give no lock to put on the WebView: we refuse rather
          // than load without a guard.
          setError(t('call.joinFailed'));
        } else setUrl(u);
      } catch (failure) {
        if (!call.alive) return;
        if (leftHere(failure)) {
          const last = VoiceNative?.snapshot();
          const reason = client.kind === 'teams' && last?.state === 'disconnected' ? last.reason : null;
          if (reason && reason !== 'client_initiated') setFailureReason(reason);
          else router.back();
        } else if (client.kind === 'teams') setFailureReason(teamsRequestFailure(failure));
        else setError(t('call.joinFailed'));
      }
    })().finally(async () => {
      if (release !== null && VoiceNative !== null) await callGone(VoiceNative, callId);
      release?.();
    });
    // A Teams call runs on the voice engine: started here (its call link), or
    // joined (a Join: the call running in the room).
    async function placedNatively(u: string): Promise<boolean> {
      const voice = VoiceNative;
      if (voice === null || rid === undefined) return false;
      const join = !u.startsWith('https://teams.microsoft.com/l/call/');
      let stopOffer: (() => void) | undefined;
      try {
        await requestMicrophone();
        if (!call.alive) return false;
        let offered: Promise<string | null> | undefined;
        setProgress(null);
        const engine: ExternalCallEngine = {
          progress: (status) => { if (call.alive) setProgress(status); },
          ...externalRoster(voice, call, callId, t, setAloneIn, setHeld, setLocalHold, setTransfer),
          start: async (identity, options) => {
            offered = new Promise((resolve) => {
              const sub = voice.addListener('localOffer', ({ sdp }) => resolve(sdp));
              const timer = setTimeout(() => resolve(null), 20_000);
              stopOffer = () => { clearTimeout(timer); sub.remove(); };
            });
            if (!await call.open(() => voice.connectExternal(callId, identity, title, false, true, externalMedia(options)))) throw new Error('voice_unavailable');
            vetShares(voice, callId);
          },
          offer: async () => {
            const sdp = offered && await call.during(offered);
            if (!sdp) throw new Error('no_offer');
            return sdp;
          },
          answer: (sdp) => voice.remoteAnswer(sdp),
          answerOffer: (sdp, renewal) => voice.remoteOffer(sdp, renewal?.fresh ?? false, renewal?.dataChannel ?? null),
          left: () => callOver(voice, callId),
          ...externalVideo(voice),
        };
        outgoing.current = !join && !joinsInRoomNative(client, rid);
        const placed = await placeNative(client, rid, engine, join);
        if (!placed) outgoing.current = false;
        return placed;
      } catch (failure) {
        if (leftHere(failure)) throw failure;
        if (voice.snapshot().room === callId) await voice.disconnect().catch(() => {});
        throw failure;
      } finally {
        stopOffer?.();
      }
    }
    // A WhatsApp call: the account's engine carries it, the voice engine its audio; no page.
    async function carriedNatively(): Promise<boolean> {
      const voice = VoiceNative;
      if (voice === null) return false;
      try {
        await requestMicrophone();
        if (!call.alive) return false;
        if (callId.startsWith('wa:') || callId.startsWith('wa-group:')) {
          ringingPcm = true;
          void voice.ringback(true).catch(() => {});
          timeout = setTimeout(stopPcmRing, 90_000);
        }
        const engine: PcmCallEngine = {
          connect: async (address) => {
            if (!await call.open(() => voice.connectPcm(callId, address, title))) throw new Error('voice_unavailable');
          },
          roster: (members) => { if (members.length > 0) stopPcmRing(); return voice.remoteRoster(members); },
          ended: (reason) => { stopPcmRing(); return voice.remoteEnded(reason); },
          left: () => new Promise((resolve) => {
            const sub = voice.addListener('change', (next) => {
              if (next.state === 'disconnected') { stopPcmRing(); sub.remove(); resolve(); }
            });
          }),
          microphone: (listener) => {
            let last: boolean | null = null;
            const sub = voice.addListener('change', (next) => {
              const on = next.microphone !== false;
              if (on !== last) { last = on; listener(on); }
            });
            return () => sub.remove();
          },
        };
        const carried = await carryNative(client, callId, engine);
        if (!carried) stopPcmRing();
        return carried;
      } catch (failure) {
        stopPcmRing();
        if (leftHere(failure)) throw failure;
        await voice.disconnect().catch(() => {});
        return false;
      }
    }
    // A Mattermost Calls plugin call runs on the voice engine only: it has no page.
    async function joinedPlugin(): Promise<boolean> {
      if (VoiceNative === null) return false;
      try {
        await requestMicrophone();
        const voice = VoiceNative;
        const joined = await nativeMattermost(client, callId);
        if (joined === null) return false;
        return await call.open(() => voice.connectMattermost(callId, joined.server, joined.token, joined.channelId, joined.userId, JSON.stringify(joined.iceServers), title, { screen: joined.screen, camera: joined.camera }));
      } catch {
        return false;
      }
    }
    async function answeredNatively(room: string): Promise<'yes' | 'no' | 'over'> {
      const voice = VoiceNative;
      if (pageOnly || voice === null) return 'no';
      try {
        await requestMicrophone();
        if (incoming && (!call.alive || !answering || !teamsRings.take(incoming, answering, room))) return 'over';
        const engine = answeringEngine(voice, call, callId, title, t, setAloneIn, setHeld, setLocalHold, setTransfer);
        return await answerNative(client, room, engine) ? 'yes' : 'no';
      } catch (failure) {
        if (leftHere(failure)) throw failure;
        if (voice.snapshot().room === callId) await voice.disconnect().catch(() => {});
        if (failure instanceof Error && failure.message === 'call_over') return 'over';
        throw failure;
      }
    }
    async function joinedHuddle(): Promise<boolean> {
      if (pageOnly || VoiceNative === null) return false;
      try {
        await requestMicrophone();
        const voice = VoiceNative;
        const chime = await nativeChime(client, callId);
        if (chime === null) return false;
        return await call.open(() => voice.connectChime(callId, chime.signalingUrl, chime.audioHost, chime.attendeeId, chime.joinToken, chime.origin, title));
      } catch {
        return false;
      }
    }
    async function joinedNatively(u: string): Promise<boolean> {
      const voice = VoiceNative;
      const jitsi = nativeJitsi(client.kind, u);
      if (pageOnly || jitsi === null || voice === null) return false;
      try {
        return await call.open(() => voice.connectJitsi(callId, jitsi.meeting, me, jitsi.token, title));
      } catch {
        return false;
      }
    }
    return () => {
      call.leave();
      stopPcmRing();
    };
  }, [client, callId, rid,membership,attempt, t, router, me, title, pageOnly, incoming, answering, placing]);

  // Handler (outside the effect): resetting the state there is legitimate.
  const retry = useCallback(() => {
    setError(null);
    setUrl(null);
    setAttempt((n) => n + 1);
  }, []);

  const finish = useCallback(() => router.back(), [router]);

  // The native call's state; a join that fails opens the meeting's page instead.
  const [snapshot, setSnapshot] = useState<VoiceSnapshot | null>(null);
  const connectedOnce = useRef(false);
  useEffect(() => {
    return () => finishConference(client, callId, connectedOnce.current);
  }, [client, callId]);
  const pcm = carriesPcm(client);
  const ringing = progress === 'ringing' && snapshot?.state !== 'reconnecting' && snapshot?.state !== 'idle';
  useEffect(() => {
    if (!native || VoiceNative === null || !outgoing.current || !ringing) return;
    const voice = VoiceNative;
    const state = voice.snapshot().state;
    if (state !== 'connecting' && state !== 'connected') return;
    void voice.ringback(true).catch(() => {});
    const stop = () => { void voice.ringback(false).catch(() => {}); };
    const timeout = setTimeout(stop, 90_000);
    return () => { clearTimeout(timeout); stop(); };
  }, [native, ringing]);
  useEffect(() => {
    if (!native || VoiceNative === null) return;
    const voice = VoiceNative;
    // A two-person call (WhatsApp, a Teams call placed from a chat) rings back,
    // then ends with the other person: no hold music.
    const two = pcm || outgoing.current;
    const held = new HoldMusic((on) => voice.holdMusic(on));
    const hold = (s: VoiceSnapshot) => held.set(holdMusic(s, two, holdMusicOn()));
    hold(voice.snapshot());
    const unsubscribe = subscribeHoldMusic(() => hold(voice.snapshot()));
    const sub = voice.addListener('change', (next) => {
      hold(next);
      setSnapshot(next);
      if (next.state === 'connected') connectedOnce.current = true;
      if (next.state !== 'disconnected') return;
      if (client.kind === 'teams' && next.reason !== 'client_initiated') {
        setFailureReason(next.reason || 'connect_failed');
        setNative(false);
      } else if (!connectedOnce.current && (next.reason === 'connect_failed' || next.reason === 'connection_failed')) {
        // Never joined: the meeting's page instead.
        setNative(false);
        setPageOnly(true);
      } else if (next.reason === 'client_initiated') finish();
      // Lost for good: the reason stays on screen until closed.
    });
    return () => {
      sub.remove();
      unsubscribe();
      held.set(false);
    };
  }, [native, finish, pcm, activeId, client.kind]);

  const current = native ? snapshot ?? VoiceNative?.snapshot() ?? null : null;
  const ended = current?.state === 'disconnected';
  const retryRoom = replacement?.room ?? rid;
  const join = !replacement && !incoming && !placing && !callId.startsWith('https://teams.microsoft.com/l/call/');
  const result = client.kind === 'teams' && (failureReason || ended)
    ? teamsCallEnd(failureReason ?? current?.reason, retryRoom, join || (!!retryRoom && joinsInRoomNative(client, retryRoom)))
    : null;
  const again = result?.retry;
  const activeTransfer = transfer?.id === activeId ? transfer : null;
  const outcome = transferResult(t, activeTransfer);
  const finishLabel = outcome || result || over ? t('common.close')
    : client.kind === 'teams' && (!current || current.state === 'connecting') ? t('common.cancel') : null;
  useEffect(() => {
    const voice = VoiceNative;
    if (!native || !voice || client.kind !== 'teams' || ended) return;
    return teamsRings.inCall(activeId, async (ring, answer) => {
      if (voice.snapshot().room !== activeId) return;
      const next = new CallAttempt(voice, ring.id);
      replacements.add(next);
      const release = callLink.hold();
      const name = ring.callerName || t('call.videoCall');
      try {
        await next.answerWaiting(() => answer(ring.rid, answeringEngine(voice, next, ring.id, name, t, setAloneIn, setHeld, setLocalHold, setTransfer, activeId)));
        if (!next.alive) return;
        outgoing.current = false;
        setProgress(null);
        setReplacement({ id: ring.id, title: name, room: ring.rid });
      } finally {
        void callGone(voice, ring.id).then(() => {
          replacements.delete(next);
          release();
        });
      }
    });
  }, [activeId, client, ended, native, replacements, t]);
  useEffect(() => () => {
    for (const call of replacements) call.leave();
  }, [replacements]);

  // Without a foreground service, Android silences the page's microphone and
  // freezes the process once the app is behind or the phone locked.
  useEffect(() => {
    if (url === null || VoiceNative === null) return;
    void VoiceNative.holdCall(title);
    const sub = VoiceNative.addListener('hangUp', finish);
    return () => {
      sub.remove();
      void VoiceNative?.releaseCall();
    };
  }, [url, title, finish]);

  // Non-null as soon as `url` is: the effect above refuses a URL whose origin
  // cannot be read. The render checks again anyway: it is the lock.
  const origin = useMemo(() => (url === null ? null : originOf(url)), [url]);
  // The call's room, its chat opened over this screen: the voice engine holds the call meanwhile, back returns here.
  const room = replacement ? null : callRoom(callId, rid);

  return (
    <View style={[styles.full, { backgroundColor: '#000', paddingTop: insets.top }]}>
      <Stack.Screen options={{ headerShown: false }} />

      <View style={[styles.bar, { borderBottomColor: c.softBorder }]}>
        <Text style={[styles.title, { color: c.text }]} numberOfLines={1}>
          {replacement?.title ?? title}
        </Text>
        {native && !outcome && room !== null && (
          <Pressable
            onPress={() => router.push({ pathname: '/room/[rid]', params: { rid: room } })}
            hitSlop={8}
            accessibilityRole="button"
            accessibilityLabel={t('voice.openChat')}
            android_ripple={{ color: c.ripple, borderless: true }}
            style={styles.chat}
          >
            <Icon name="chat-message-new" size={22} color={c.secondaryText} />
          </Pressable>
        )}
        <Pressable
          onPress={finish}
          hitSlop={10}
          accessibilityRole="button"
          accessibilityLabel={finishLabel ?? t('call.endCall')}
          style={({ pressed }) => [
            styles.finish,
            { backgroundColor: c.errorCard, opacity: pressed ? 0.7 : 1 },
          ]}
        >
          <Text style={[styles.finishText, { color: c.errorText }]}>{finishLabel ?? t('call.end')}</Text>
        </Pressable>
      </View>

      {outcome ? (
        <TransferResult c={c} message={outcome} close={finish} />
      ) : result ? (
        <EndedCall c={c} reason={result.reason} onClose={finish}
          retry={again && { label: t(again.label), run: () => repeat(again.room, replacement?.title ?? title, !!replacement) }}
          link={replacement ? null : teamsLink} />
      ) : native ? (
        <NativeCall key={activeId} c={c} client={client} progress={progress} lastParticipant={aloneIn === activeId} heldBy={held?.id === activeId ? held.name : null}
          transfer={current?.room === activeId ? activeTransfer : null} self={self}
          search={sync.phase === 'ready' && client.kind === 'teams' && sync.account === foldAccount(client.baseUrl, self)
            ? sync.provider.searchPeople : undefined}
          hold={localHold?.id === activeId && current?.room === activeId ? localHold : null} title={replacement?.title ?? title} snapshot={current} onClose={finish} />
      ) : over ? (
        <EndedCall c={c} reason="cancelled" onClose={finish} />
      ) : error !== null ? (
        <View style={styles.center}>
          <Text style={[styles.errorMessage, { color: c.errorText }]}>{error}</Text>
          <Pressable onPress={retry} style={styles.retry}>
            <Text style={[styles.retryText, { color: c.cyan }]}>{t('common.retry')}</Text>
          </Pressable>
        </View>
      ) : url === null || origin === null ? (
        <View style={styles.center}>
          <ActivityIndicator color={c.accent} size="large" />
          <Text style={[styles.loadingText, { color: c.dimmed }]}>{t('call.connecting')}</Text>
        </View>
      ) : (
        <WebView
          source={{ uri: withoutJitsiInterstitial(url) }}
          style={styles.full}
          userAgent={UA_MOBILE}
          // Jitsi starts audio/video without an explicit user gesture.
          mediaPlaybackRequiresUserAction={false}
          allowsInlineMediaPlayback
          // iOS: grants camera/mic without asking each time (no-op on Android).
          mediaCapturePermissionGrantType="grant"
          domStorageEnabled
          originWhitelist={[origin]}
          // A Jitsi link with target=_blank stays in the WebView instead of opening
          // a ghost window we would never see.
          setSupportMultipleWindows={false}
          // Black background + spinner while loading: no white flash.
          startInLoadingState
          renderLoading={() => (
            <View style={styles.veil}>
              <ActivityIndicator color={c.accent} size="large" />
            </View>
          )}
          // Only lets navigation happen on the conference's origin. An app link
          // (intent://, org.jitsi.meet://) would crash with ERR_UNKNOWN_URL_SCHEME,
          // and any https would inherit camera and mic without a prompt; see
          // `originOf` at the top of the file.
          onShouldStartLoadWithRequest={(req) => req.url === 'about:blank' || sameOrigin(req.url, origin)}
          onNavigationStateChange={(nav) => {
            // Hanging up sends Jitsi to a "close" page: we hand control back to the
            // room. The "End" button remains the guaranteed exit.
            if (/\/close\d*(\.html)?/.test(nav.url)) finish();
          }}
          onError={() => setError(t('call.loadFailed'))}
        />
      )}
    </View>
  );
}

/** A call over: why, until it is closed. */
function EndedCall({ c, reason, onClose, retry, link }: {
  c: Colors;
  reason: string | null | undefined;
  onClose: () => void;
  retry?: { label: string; run: () => void } | null;
  link?: string | null;
}) {
  const t = useT();
  return (
    <View style={styles.center}>
      <Text style={[styles.loadingText, { color: c.text }]}>{t('call.ended', { reason: endReason(t, reason) })}</Text>
      {retry && (
        <Pressable onPress={retry.run} accessibilityRole="button" style={styles.retry}>
          <Text style={[styles.retryText, { color: c.cyan }]}>{retry.label}</Text>
        </Pressable>
      )}
      {link && (
        <Pressable onPress={() => { void Linking.openURL(link); }} accessibilityRole="button" style={styles.retry}>
          <Text style={[styles.controlText, { color: c.secondaryText }]}>{t('call.openTeams')}</Text>
        </Pressable>
      )}
      <Pressable onPress={onClose} accessibilityRole="button" style={[styles.finish, { backgroundColor: c.card }]}>
        <Text style={[styles.controlText, { color: c.text }]}>{t('common.close')}</Text>
      </Pressable>
    </View>
  );
}

/** Why a native call ended, in words. */
function endReason(t: T, reason: string | null | undefined): string {
  switch (reason) {
    case 'voice_unavailable': return t('call.voiceUnavailable');
    case 'connection_lost': case 'connection_closed': return t('call.endConnectionLost');
    case 'connection_failed': case 'media_refused': return t('call.endMediaFailed');
    case 'terminated': case 'transport_replaced': return t('call.endServer');
    case 'meeting_ended': case 'teams_signalling': return t('call.endServer');
    case 'connect_failed': case 'refused': case 'at_capacity': return t('call.endJoinFailed');
    case 'remote_ended': return t('call.endRemote');
    case 'no_answer': return t('call.endNoAnswer');
    case 'declined': return t('call.endDeclined');
    case 'busy': return t('call.endBusy');
    case 'unavailable': return t('call.endUnavailable');
    case 'not_allowed': return t('call.endNotAllowed');
    case 'not_found': return t('call.endNotFound');
    case 'cancelled': return t('call.endCancelled');
    case 'answered_elsewhere': return t('call.endAnsweredElsewhere');
    case 'timed_out': return t('call.endTimedOut');
    case 'duplicate_identity': return t('call.endElsewhere');
    case 'removed': return t('call.endRemoved');
    default:
      if (reason?.startsWith('teams_end:')) return t('call.endTeamsCode', { code: reason.slice('teams_end:'.length) });
      return reason ? reason : t('call.endServer');
  }
}

/** The own camera on or off; it asks for the camera first. */
async function toggleCamera(on: boolean, t: T): Promise<void> {
  if (on) return VoiceNative?.setCamera(false);
  if (Platform.OS === 'android' && await PermissionsAndroid.request(PermissionsAndroid.PERMISSIONS.CAMERA) !== PermissionsAndroid.RESULTS.GRANTED) {
    notify(t('voice.cameraDenied'));
    return;
  }
  await VoiceNative?.setCamera(true);
}

/** What the voice engine's external calls take besides their audio: the offers' extra sections and the relays. */
function externalMedia(options: Parameters<ExternalCallEngine['start']>[1]): ExternalMedia {
  return {
    dataChannel: options?.dataChannel ?? null,
    receiveVideos: options?.receiveVideos ?? 0,
    videoUpFront: options?.videoUpFront === true,
    iceServers: JSON.stringify(options?.iceServers ?? []),
  };
}

type RemoteHold = { id: string; name: string };
type SetHeld = (held: RemoteHold | null) => void;

function externalRoster(voice: NonNullable<typeof VoiceNative>, call: CallAttempt, callId: string, t: T,
  setAloneIn: (id: string | null) => void, setHeld: SetHeld, showHold: ShowHold, showTransfer: ShowTransfer): Pick<ExternalCallEngine, 'roster' | 'lastParticipant' | 'remoteHold' | 'localHold' | 'ended'> {
  const current = () => call.alive && voice.snapshot().room === callId;
  return {
    localHold: Platform.OS === 'android' ? teamsHold(voice, callId, () => call.alive, showHold, showTransfer) : undefined,
    ended: async (reason) => { if (current()) await voice.remoteEnded(reason); },
    lastParticipant: (alone) => { if (current()) setAloneIn(alone ? callId : null); },
    remoteHold: (name) => { if (current()) setHeld(name === null ? null : { id: callId, name }); },
    roster: (members) => voice.remoteRoster(members.map(({ id, name, muted, held }) => ({
      id, muted, name: held ? t('call.memberHeld', { name }) : name,
    }))),
  };
}

function answeringEngine(voice: NonNullable<typeof VoiceNative>, call: CallAttempt, callId: string, title: string, t: T,
  setAloneIn: (id: string | null) => void, setHeld: SetHeld, showHold: ShowHold, showTransfer: ShowTransfer, replacing?: string): ExternalCallEngine {
  return {
    start: async (identity, options) => {
      const media = { ...externalMedia(options), replacing };
      if (!await call.open(() => voice.connectExternal(callId, identity, title, true, true, media), replacing)) throw new Error('voice_unavailable');
      vetShares(voice, callId);
    },
    ...externalRoster(voice, call, callId, t, setAloneIn, setHeld, showHold, showTransfer),
    offer: () => Promise.reject(new Error('answering')),
    answer: (sdp) => voice.remoteAnswer(sdp),
    answerOffer: (sdp, renewal) => call.during(voice.remoteOffer(sdp, renewal?.fresh ?? false, renewal?.dataChannel ?? null)),
    left: () => callOver(voice, callId),
    ...externalVideo(voice),
  };
}

/** Until this call is over, a share is on only once the call's provider took it. */
function vetShares(voice: NonNullable<typeof VoiceNative>, callId: string): void {
  callShare.begin(true);
  void callOver(voice, callId).then(() => {
    if (!voice.snapshot().room || voice.snapshot().room === callId) callShare.begin(false);
  }, () => {});
}

/** The voice engine's microphone and video, for a call whose signalling the app speaks (Teams): its later offers and a refused one, what this side sends, whose the other side's videos are, and its data channel. */
function externalVideo(voice: NonNullable<typeof VoiceNative>): Pick<ExternalCallEngine, 'offers' | 'screenWanted' | 'shareAccepted' | 'shareEnded' | 'offerRejected' | 'offerAgain' | 'signalling' | 'newOffer' | 'microphone' | 'setMicrophone' | 'spoken' | 'sending' | 'sent' | 'videos' | 'sendData' | 'data' | 'media'> {
  return {
    media: (listener) => {
      const sub = voice.addListener('media', listener);
      return () => sub.remove();
    },
    offerRejected: () => voice.offerRejected(),
    offerAgain: () => voice.offerAgain(),
    signalling: async (up) => voice.signalling?.(up),
    newOffer: () => new Promise((resolve) => {
      const done = (sdp: string | null) => { clearTimeout(timer); sub.remove(); resolve(sdp); };
      const timer = setTimeout(() => done(null), 10_000);
      const sub = voice.addListener('localOffer', ({ sdp, fresh }) => { if (fresh === true) done(sdp); });
      voice.newOffer().catch(() => done(null));
    }),
    microphone: () => voice.snapshot().microphone !== false,
    setMicrophone: (on) => voice.setMicrophone(on),
    spoken: (listener) => {
      let last = voice.snapshot().microphone !== false;
      const sub = voice.addListener('change', (next) => {
        const on = next.microphone !== false;
        if (on !== last) { last = on; listener(); }
      });
      return () => sub.remove();
    },
    shareAccepted: (accepted) => callShare.take(accepted),
    shareEnded: async (why) => {
      if (voice.snapshot().sharing !== true) return;
      callShare.end(why);
      await voice.stopScreenShare().catch(() => {});
    },
    offers: (listener) => {
      const sub = voice.addListener('localOffer', ({ sdp, restart, fresh }) => listener(sdp, { restart: restart === true, fresh: fresh === true }));
      return () => sub.remove();
    },
    sending: () => {
      const now = voice.snapshot();
      const captured = now.participants.some((p) => p.local && p.screen === true);
      return { camera: now.camera === true, screen: now.sharing === true && (captured || callShare.get().taken) };
    },
    sent: (listener) => {
      let last = '';
      const sub = voice.addListener('change', (next) => {
        const local = next.participants.find((p) => p.local);
        const now = { camera: local?.camera === true, screen: local?.screen === true };
        const key = `${now.camera} ${now.screen}`;
        if (key !== last) { last = key; listener(now); }
      });
      return () => sub.remove();
    },
    videos: (videos) => voice.remoteVideos(videos),
    sendData: (data) => voice.sendData(Array.from(data)),
    screenWanted: async ({ blocks, rate, bits, fresh }) => voice.screenWanted?.(blocks, rate, bits, fresh),
    data: (listener) => {
      const sub = voice.addListener('data', ({ data }) => listener(Uint8Array.from(data)));
      return () => sub.remove();
    },
  };
}

/**
 * A native call, drawn as the Vibez voice screen: a tile per person whose
 * border lights while they speak, their camera filling it, a shared screen on a
 * stage with the people in a strip, and the same control buttons, camera and
 * screen only where the provider takes them. A lost call shows "Reconnecting…"
 * while the engine joins again; one that ends stays on screen with the reason.
 */
function NativeCall({ c, client, progress, lastParticipant, heldBy, hold, transfer, self, search, title, snapshot, onClose }: {
  transfer: CallTransfer | null; self: string; search?: SearchPeople;
  hold: CallHold | null; title: string; heldBy: string | null; lastParticipant: boolean; progress: CallProgress | null; c: Colors; client: RestClient; snapshot: VoiceSnapshot | null; onClose: () => void }) {
  // A provider that gives only ids (a Slack huddle): each name read once.
  const [volume, setVolume] = useState(1);
  const [noise, setNoise] = useState(true);
  const [screenAspect, setScreenAspect] = useState(0);
  const { taken } = useSyncExternalStore(callShare.subscribe, callShare.get);
  useEffect(() => {
    if (client.kind !== 'teams') return;
    const sub = VoiceNative?.addListener('media', news => {
      const frame = news.kind === 'picture' && !news.own ? news : news.kind === 'sample' ? news.sample.screenReceived : null;
      if (frame) setScreenAspect(frame.height > 0 ? frame.width / frame.height : 0);
    });
    return () => sub?.remove();
  }, [client.kind]);
  const [names, setNames] = useState<Readonly<Record<string, string>>>({});
  const asked = useRef(new Set<string>());
  const unnamed = (snapshot?.participants ?? []).filter((p) => !p.local && !p.name).map((p) => p.identity).join(' ');
  useEffect(() => {
    for (const identity of unnamed.split(' ').filter((id) => id !== '' && !asked.current.has(id))) {
      asked.current.add(identity);
      void callPersonName(client, identity).then(
        (name) => {
          if (name !== null) setNames((known) => ({ ...known, [identity]: name }));
        },
        () => {},
      );
    }
  }, [client, unnamed]);
  const t = useT();
  const [area, setArea] = useState({ width: 0, height: 0 });
  useEffect(() => {
    const subscription = VoiceNative?.addListener('videoDeclined', () => notify(t('call.videoDeclined')));
    return () => subscription?.remove();
  }, [t]);
  const progressLabel = progress === 'ringing' ? t('call.remoteRinging') : progress === 'voicemail' ? t('call.voicemail') : progress === 'forwarded' ? t('call.forwarded') : null;
  if (snapshot === null || snapshot.state === 'connecting' || snapshot.state === 'idle') {
    return (
      <View style={styles.center}>
        <ActivityIndicator color={c.accent} size="large" />
        <Text style={[styles.loadingText, { color: c.dimmed }]}>{progressLabel ?? t('call.connecting')}</Text>
      </View>
    );
  }
  if (snapshot.state === 'disconnected') return <EndedCall c={c} reason={snapshot.reason} onClose={onClose} />;
  if (transfer && transfer.state.phase !== 'available') {
    const peer = snapshot.participants.find(p => p.identity === transfer.state.peer)?.name || names[transfer.state.peer] || title;
    return (
      <TransferPanel key={transfer.state.peer} c={c} transfer={transfer} peer={peer} self={self} search={search}
        connected={snapshot.state === 'connected'} resume={() => hold?.press('resume')} />
    );
  }
  const muted = snapshot.microphone === false || snapshot.deafened === true;
  const cards: VoiceCard[] = snapshot.participants.map((p) => ({
    uid: p.identity, name: p.local ? t('voice.you') : (p.name || names[p.identity] || p.identity), speaking: p.speaking, muted: p.muted,
    deafened: p.deafened === true, local: false, camera: p.camera === true, screen: p.screen === true, mutedHere: false,
  }));
  const sends = callSends(snapshot);
  const silent = snapshot.localHold || (hold !== null && hold.state.phase !== 'live');
  const actions = hold ? holdActions(hold.state, snapshot.state === 'connected') : [];
  const connected = lastParticipant ? t('call.lastParticipant') : heldBy === null ? t('voice.connected')
    : heldBy ? t('call.heldBy', { name: heldBy }) : t('call.held');
  const toggleShare = () => {
    const voice = VoiceNative;
    if (!voice) return;
    if (snapshot.sharing) {
      void voice.stopScreenShare();
      return;
    }
    const teams = client.kind === 'teams';
    const presenter = teams ? screenPresenter(snapshot) : undefined;
    const start = () => {
      if (teams && !canStartShare(voice.snapshot(), snapshot.room, presenter)) return;
      callShare.press();
      void voice.startScreenShare();
    };
    if (presenter === undefined) return start();
    Alert.alert(t('call.takeOver'), t('call.replaceScreen'), [
      { text: t('common.cancel'), style: 'cancel' },
      { text: t('call.shareInstead'), onPress: start },
    ], dismissible());
  };
  const sharing = onStage(snapshot.participants);
  const sharer = cards.find((card) => card.uid === sharing?.identity);
  const layout = arrangeTiles(cards.length, area.width, area.height);
  const rows: VoiceCard[][] = [];
  for (let i = 0; i < cards.length; i += layout.columns) rows.push(cards.slice(i, i + layout.columns));
  return (
    <View style={styles.full}>
      <CallStatus c={c} hold={hold} title={title} reconnecting={snapshot.state === 'reconnecting'} label={progressLabel ?? connected} />
      <SharingBanner c={c} engine={snapshot} onStop={() => void VoiceNative?.stopScreenShare()} />
      {sharer !== undefined && VoiceVideoView !== null ? (
        <ScreenStage c={c} client={null} sharer={sharer} cards={cards}
          liveUid={client.kind === 'teams' ? livePreview(snapshot, taken) : undefined}
          zoomAspect={client.kind === 'teams' && !sharing?.local ? screenAspect : undefined} />
      ) : (
        <View style={styles.grid} onLayout={e => setArea({ width: e.nativeEvent.layout.width, height: e.nativeEvent.layout.height })}>
          {area.width > 0 && rows.map(row => (
            <View key={row[0]!.uid} style={styles.gridRow}>
              {row.map(card => (
                <VoiceTile key={card.uid} c={c} client={null} card={card} width={layout.width} height={layout.height} you={t('voice.you')} />
              ))}
            </View>
          ))}
        </View>
      )}
      <View style={{ paddingHorizontal: 20 }}>
        <Text style={{ color: c.dimmed }}>{t('voice.inputVolume')}</Text>
        <Slider c={c} label={t('voice.inputVolume')} value={volume} format={v => Math.round(v * 100) + '%'}
          onChange={v => { setVolume(v); void VoiceNative?.setInputVolume(v); }} />
        {!carriesPcm(client) && (
          <View style={{ flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' }}>
            <Text style={{ color: c.text }}>{t('voice.noise')}</Text>
            <Switch accessibilityLabel={t('voice.noise')} value={noise} onValueChange={on => {
              setNoise(on); void VoiceNative?.setNoiseSuppression(on);
            }} />
          </View>
        )}
      </View>
      {hold && actions.length > 0 && (
        <View style={styles.holdActions}>
          {transfer && search && snapshot.state === 'connected' && (
            <Pressable accessibilityRole="button" onPress={transfer.choose}
              android_ripple={{ color: c.ripple }} style={[styles.holdButton, { backgroundColor: c.card }]}>
              <Text style={[styles.controlText, { color: c.cyan }]}>{t('call.transfer')}</Text>
            </Pressable>
          )}
          {actions.map(action => (
            <Pressable key={action} accessibilityRole="button" onPress={() => hold.press(action)}
              android_ripple={{ color: c.ripple }} style={[styles.holdButton, { backgroundColor: c.card }]}>
              <Text style={[styles.controlText, { color: c.cyan }]}>{holdButton(t, hold.state, action)}</Text>
            </Pressable>
          ))}
        </View>
      )}
      <View style={styles.controls}>
        <ControlButton c={c} label={muted ? t('voice.unmute') : t('voice.mute')} icon={muted ? 'microphone-disabled' : 'audio-input-microphone'}
          active={muted} onPress={() => void VoiceNative?.setMicrophone(muted)} />
        <ControlButton c={c} label={snapshot.deafened ? t('voice.undeafen') : t('voice.deafen')}
          icon={snapshot.deafened ? 'audio-volume-muted' : 'audio-headphones'} active={snapshot.deafened === true}
          onPress={() => void VoiceNative?.setDeafened(!snapshot.deafened)} />
        {sends.camera && !silent && (
          <ControlButton c={c} label={snapshot.camera ? t('voice.cameraOff') : t('voice.camera')} icon="camera-web" active={snapshot.camera === true}
            onPress={() => void toggleCamera(snapshot.camera === true, t)} />
        )}
        {sends.screen && !silent && heldBy === null && (
          <ControlButton c={c} label={snapshot.sharing ? t('voice.stopScreen') : t('voice.shareScreen')} icon="video-display" active={snapshot.sharing === true}
            onPress={toggleShare} />
        )}
        <ControlButton c={c} label={t('voice.leave')} icon="call-stop" danger onPress={onClose} />
      </View>
    </View>
  );
}

function CallStatus({ c, hold, title, reconnecting, label }: {
  c: Colors; hold: CallHold | null; title: string; reconnecting: boolean; label: string;
}) {
  const t = useT();
  const [now, setNow] = useState(() => Date.now());
  const phase = hold?.state.phase;
  useEffect(() => {
    if (phase !== 'held') return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [phase]);
  const status = hold && holdLabel(t, hold.state, title, now);
  const failed = phase === 'holdFailed' || phase === 'resumeFailed';
  return (
    <Text accessibilityLiveRegion={phase === 'held' ? 'none' : 'polite'}
      style={[styles.status, { color: failed ? c.errorText : reconnecting ? c.dimmed : c.online }]}>
      {status ?? (reconnecting ? t('voice.reconnecting') : label)}
    </Text>
  );
}

const styles = StyleSheet.create({
  holdActions: { flexDirection: 'row', flexWrap: 'wrap', justifyContent: 'center', gap: 8, paddingHorizontal: 12 },
  holdButton: { borderRadius: 22, minHeight: 44, justifyContent: 'center', paddingHorizontal: 18, overflow: 'hidden' },
  status: { fontFamily: FONTS.bodyBold, fontSize: 13, textAlign: 'center', paddingTop: 12 },
  grid: { flex: 1, margin: 12, gap: TILE_GAP, justifyContent: 'center' },
  gridRow: { flexDirection: 'row', justifyContent: 'center', gap: TILE_GAP },
  controls: { flexDirection: 'row', justifyContent: 'center', gap: 12, padding: 20 },
  controlText: { fontFamily: FONTS.bodyStrong, fontSize: 15 },
  full: { flex: 1 },
  veil: {
    position: 'absolute',
    top: 0,
    left: 0,
    right: 0,
    bottom: 0,
    backgroundColor: '#000',
    alignItems: 'center',
    justifyContent: 'center',
  },
  center: { flex: 1, alignItems: 'center', justifyContent: 'center', gap: 14, padding: 24 },
  bar: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: 12,
    paddingHorizontal: 16,
    paddingVertical: 10,
    borderBottomWidth: StyleSheet.hairlineWidth,
  },
  title: { fontFamily: FONTS.title, fontSize: 16, flexShrink: 1, flexGrow: 1 },
  chat: { padding: 4 },
  finish: { borderRadius: 20, paddingHorizontal: 16, paddingVertical: 8 },
  finishText: { fontFamily: FONTS.bodyStrong, fontSize: 14 },
  loadingText: { fontFamily: FONTS.body, fontSize: 14 },
  errorMessage: { fontFamily: FONTS.bodyBold, fontSize: 15, textAlign: 'center' },
  retry: { paddingVertical: 8, paddingHorizontal: 16 },
  retryText: { fontFamily: FONTS.bodyBold, fontSize: 15 },
});
