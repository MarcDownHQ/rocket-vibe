/**
 * Voice on a Vibez server (docs/protocol/VOICE.md), as the screens see it:
 * the account's one voice session (`lib/voice.ts` over modules/voice), who is
 * connected in each room (the live snapshot), rings, and the shared widgets.
 */
import { AudioModule } from 'expo-audio';
import { useRouter } from 'expo-router';
import * as SecureStore from 'expo-secure-store';
import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { Alert, Modal, PermissionsAndroid, Platform, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { dismissible } from './alerts.ts';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import Animated, { useAnimatedStyle, useSharedValue, withRepeat, withSequence, withTiming } from 'react-native-reanimated';

import { callShare, shareOf, type ShareNotice } from '../lib/callShare.ts';
import { quietNow } from '../lib/quiet.ts';
import { nativeRoomPermalink } from '../lib/roomLinks.ts';
import { avatarUrl } from '../lib/upload.ts';
import type { RestClient } from '../lib/rest.ts';
import { DEFAULT_LISTENING, type Listening, type ListeningStore, VoiceController, type VoiceView } from '../lib/voice.ts';
import { CryptoNative } from '../modules/crypto-native/index.ts';
import { VoiceNative, VoiceVideoView } from '../modules/voice/index.ts';
import type { NativeChat } from '../providers/vibez/chat.ts';
import type { VoiceParticipant, VoiceRing } from '../providers/vibez/protocol.generated.ts';
import { ShareZoom } from './shareZoom.tsx';
import { useT } from './i18n.ts';
import { useAvatarEtags } from './identities.tsx';
import { AvatarTile } from './kit.tsx';
import { useSession } from './session.tsx';
import { useSync } from './sync.tsx';
import { type Colors, FONTS, useColors } from './theme.ts';
import { Icon, type IconName, InlineIcon } from './icon.tsx';
import { holdMusicOn, subscribeHoldMusic } from './holdMusicSetting.ts';
import { notify } from './toast.tsx';

const controllers = new WeakMap<NativeChat, VoiceController>();

/** This device's listening choices, kept between runs (not secret, but the app's one store). */
const LISTENING_KEY = 'voice-listening';
const listeningStore: ListeningStore = {
  load: () => SecureStore.getItemAsync(LISTENING_KEY),
  save: json => SecureStore.setItemAsync(LISTENING_KEY, json),
};

/** The signed-in native chat, when this build and its server both offer voice. */
function useVoiceChat(): NativeChat | null {
  const sync = useSync();
  if (sync.phase !== 'ready' || !VoiceNative || sync.capabilities.voice !== true) return null;
  return sync.provider.native?.chat ?? null;
}

export function useVoiceController(): VoiceController | null {
  const chat = useVoiceChat();
  if (!chat || !VoiceNative) return null;
  let controller = controllers.get(chat);
  if (!controller) {
    controller = new VoiceController(VoiceNative, {
      joinVoice: (room, ring, e2ee) => chat.joinVoice(room, ring, e2ee),
      leaveVoice: () => chat.leaveVoice(),
      acceptRing: (id, e2ee) => chat.acceptRing(id, e2ee),
      voiceKey: room => chat.voiceKey(CryptoNative, room),
      declineRing: id => chat.declineRing(id),
      claimScreen: () => chat.claimScreen(),
      releaseScreen: () => chat.releaseScreen(),
    }, listeningStore);
    const created = controller;
    created.setHoldMusic(holdMusicOn());
    subscribeHoldMusic(() => created.setHoldMusic(holdMusicOn()));
    controllers.set(chat, controller);
  }
  return controller;
}

const IDLE_VIEW: VoiceView = { phase: 'idle', room: null, microphone: true, deafened: false, camera: false, sharing: false, pictured: false, encrypted: false, participants: [], route: null, routes: [], ring: null, ended: null, direct: false };

export function useVoice(): VoiceView {
  const controller = useVoiceController();
  const subscribe = useCallback((fn: () => void) => controller?.subscribe(fn) ?? (() => {}), [controller]);
  return useSyncExternalStore(subscribe, () => controller?.state ?? IDLE_VIEW);
}

/** Volumes, people muted here, the noise remover, the share's quality. */
export function useListening(): Listening {
  const controller = useVoiceController();
  const subscribe = useCallback((fn: () => void) => controller?.subscribe(fn) ?? (() => {}), [controller]);
  return useSyncExternalStore(subscribe, () => controller?.listening ?? DEFAULT_LISTENING);
}

/** The microphone's level, 0 to 1, while the screen using it is shown. */
export function useInputLevel(): number {
  const [level, setLevel] = useState(0);
  useEffect(() => {
    const subscription = VoiceNative?.addListener('level', e => setLevel(e.level));
    return () => subscription?.remove();
  }, []);
  return level;
}

/** Reminds whoever speaks with the microphone off in a voice room that they are muted. */
export function MutedSpeechHost() {
  const t = useT();
  useEffect(() => {
    const subscription = VoiceNative?.addListener('mutedSpeech', () => notify(t('voice.mutedSpeech')));
    return () => subscription?.remove();
  }, [t]);
  return null;
}

/** The live snapshot (2 s, server side): who is in each room's voice session. */
function useLive() {
  const sync = useSync();
  const live = sync.phase === 'ready' ? sync.provider.native?.chat.live : undefined;
  const subscribe = useCallback((fn: () => void) => (live ? live.subscribe(fn) : () => {}), [live]);
  return useSyncExternalStore(subscribe, () => live?.state ?? null);
}

const NO_PARTICIPANTS: VoiceParticipant[] = [];
export function useRoomVoice(rid: string): VoiceParticipant[] {
  const state = useLive();
  return state?.rooms.find(r => r.room_id === rid)?.voice ?? NO_PARTICIPANTS;
}

/** A display name for a connected account, from the live profiles. */
export function usePeople(): (uid: string) => { name: string; username: string } {
  const state = useLive();
  return useCallback((uid: string) => {
    const user = state?.profiles?.find(p => p.user.id === uid)?.user
      ?? state?.rooms.flatMap(r => r.voice ?? []).find(v => v.user.id === uid)?.user;
    return { name: user?.display_name || user?.username || '…', username: user?.username ?? '' };
  }, [state]);
}

/** The microphone is asked for at the first join; refused, the call only listens. */
async function microphoneAllowed(): Promise<boolean> {
  if (Platform.OS === 'ios') return (await AudioModule.requestRecordingPermissionsAsync()).granted;
  if (Platform.OS !== 'android') return true;
  const asked = [PermissionsAndroid.PERMISSIONS.RECORD_AUDIO];
  if (Number(Platform.Version) >= 31) asked.push(PermissionsAndroid.PERMISSIONS.BLUETOOTH_CONNECT);
  if (Number(Platform.Version) >= 33) asked.push(PermissionsAndroid.PERMISSIONS.POST_NOTIFICATIONS);
  const result = await PermissionsAndroid.requestMultiple(asked);
  return result[PermissionsAndroid.PERMISSIONS.RECORD_AUDIO] === PermissionsAndroid.RESULTS.GRANTED;
}

type T = ReturnType<typeof useT>;
function refusal(t: T, error: unknown): string {
  const code = (error as { code?: unknown })?.code;
  if (code === 'voice_encrypted_room') return t('voice.encrypted');
  if (code === 'voice_key_unavailable') return t('voice.keyUnavailable');
  if (code === 'voice_unavailable') return t('voice.unavailable');
  return t('voice.joinFailed');
}

/**
 * Joins a room's voice session and opens its screen. `ring` calls the other
 * member of a DM; `direct` (a DM) hangs up when they leave, and gives the
 * chat back. Resolves false when the join was refused (already said).
 */
export function useJoinVoice(): (room: string, title: string, ring?: boolean, direct?: boolean) => Promise<boolean> {
  const controller = useVoiceController();
  const router = useRouter();
  const t = useT();
  const { state } = useSession();
  return useCallback(async (room, title, ring = false, direct = false) => {
    if (!controller) return false;
    router.push({ pathname: '/voice/[rid]', params: { rid: room, title, ...(direct ? { direct: '1' } : {}) } });
    // Already in it: the screen only, unless calling a direct room again
    // where nobody else is (the join asks the server to ring once more).
    const alone = !controller.state.participants.some(p => !p.local);
    if (controller.state.room === room && controller.state.phase !== 'idle' && !(ring && alone)) return true;
    const microphone = await microphoneAllowed();
    if (!microphone) notify(t('voice.micDenied'));
    const link = state.phase === 'connected' ? nativeRoomPermalink(state.session, room) : null;
    try {
      await controller.join(room, { title, ring, microphone, link, direct });
      return true;
    } catch (error) {
      Alert.alert(t('voice.title'), refusal(t, error), undefined, dismissible());
      return false;
    }
  }, [controller, router, t, state]);
}

/** An avatar whose ring lights up while its person speaks. */
export function SpeakingAvatar({
  c, client, uid, name, speaking, size = 44, radius = 15,
}: { c: Colors; client: RestClient | null; uid: string; name: string; speaking: boolean; size?: number; radius?: number }) {
  const etags = useAvatarEtags();
  const glow = useSharedValue(0);
  useEffect(() => {
    glow.value = speaking
      ? withRepeat(withSequence(withTiming(1, { duration: 280 }), withTiming(0.6, { duration: 420 })), -1, true)
      : withTiming(0, { duration: 220 });
  }, [speaking, glow]);
  const ring = useAnimatedStyle(() => ({ opacity: glow.value }));
  const pad = Math.max(2, Math.round(size / 16));
  return (
    <View style={{ padding: pad }}>
      <Animated.View
        pointerEvents="none"
        style={[StyleSheet.absoluteFill, { borderRadius: radius + pad, borderWidth: pad, borderColor: c.online }, ring]}
      />
      <AvatarTile
        c={c}
        hueKey={uid}
        initial={name.charAt(0)}
        size={size}
        radius={radius}
        uri={client === null ? undefined : avatarUrl(client, { uid, etag: etags.byUid.get(uid) })}
      />
    </View>
  );
}

/**
 * The connected accounts, indented under a room of the list. The ring lights
 * up for the session this device is in (LiveKit says who speaks; the 2 s
 * snapshot is too slow for that).
 */
export function VoiceOccupants({ c, rid, client }: { c: Colors; rid: string; client: RestClient }) {
  const occupants = useRoomVoice(rid);
  const voice = useVoice();
  const t = useT();
  const listening = useListening();
  const openPerson = usePersonSheet();
  const { state } = useSession();
  const me = state.phase === 'connected' ? state.session.userId : null;
  if (occupants.length === 0) return null;
  const mine = voice.room === rid;
  return (
    <View style={styles.occupants}>
      {occupants.map(o => {
        const local = mine ? voice.participants.find(p => p.identity === o.user.id) : undefined;
        const name = o.user.display_name || o.user.username;
        return (
          <Pressable key={o.user.id} style={styles.occupant} delayLongPress={350}
            onLongPress={o.user.id === me ? undefined : () => openPerson(o.user.id, name)}>
            <SpeakingAvatar c={c} client={client} uid={o.user.id} name={o.user.display_name} speaking={local?.speaking ?? false} size={22} radius={8} />
            <Text style={[styles.occupantName, { color: c.secondaryText }]} numberOfLines={1}>
              {o.user.display_name || o.user.username}
            </Text>
            {(local?.muted ?? o.muted) && <Icon name="microphone-disabled" size={12} color={c.dimmed} label={t('voice.stateMuted')} />}
            {(local?.deafened ?? o.deafened) && <Icon name="audio-volume-muted" size={12} color={c.dimmed} label={t('voice.stateDeafened')} />}
            {(local?.camera ?? o.camera) === true && <Icon name="camera-web" size={12} color={c.dimmed} label={t('voice.stateCamera')} />}
            {(local?.screen ?? o.screen) === true && <Icon name="video-display" size={12} color={c.dimmed} label={t('voice.stateScreen')} />}
            {listening.people[o.user.id]?.muted === true && (
              <Icon name="notifications-disabled" size={12} color={c.dimmed} label={t('voice.mutedHere')} />
            )}
          </Pressable>
        );
      })}
    </View>
  );
}

/** Someone's volume here and a mute for this side only, in a native sheet. */
export function usePersonSheet(): (uid: string, name: string) => void {
  const router = useRouter();
  return useCallback((uid, name) => router.push({ pathname: '/voice/person', params: { uid, name } }), [router]);
}

export function ControlButton({ c, label, icon, active, danger, onPress }: { c: Colors; label: string; icon: IconName; active?: boolean; danger?: boolean; onPress: () => void }) {
  return (
    <Pressable
      onPress={onPress}
      hitSlop={6}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ selected: active }}
      android_ripple={{ color: c.ripple, borderless: true }}
      style={[styles.control, { backgroundColor: danger ? c.danger : active ? c.border : c.card }]}
    >
      <Icon name={icon} size={18} color={danger ? c.onAccent : c.text} />
    </Pressable>
  );
}

/** Someone shown on a voice screen. */
export type VoiceCard = {
  uid: string; name: string; speaking: boolean; muted: boolean; deafened: boolean; local: boolean;
  camera: boolean; screen: boolean; mutedHere: boolean;
};

/** The border that lights up while the person speaks. */
export function useVoiceGlow(speaking: boolean) {
  const glow = useSharedValue(0);
  useEffect(() => { glow.value = withTiming(speaking ? 1 : 0, { duration: speaking ? 120 : 320 }); }, [speaking, glow]);
  return useAnimatedStyle(() => ({ opacity: glow.value }));
}

/** Muted, deafened, muted for this side. */
function VoiceStateIcons({ card }: { card: VoiceCard }) {
  const c = useColors();
  const t = useT();
  return (
    <>
      {card.muted && <Icon name="microphone-disabled" size={12} color={c.dimmed} label={t('voice.stateMuted')} />}
      {card.deafened && <Icon name="audio-volume-muted" size={12} color={c.dimmed} label={t('voice.stateDeafened')} />}
      {card.mutedHere && <Icon name="notifications-disabled" size={12} color={c.dimmed} label={t('voice.mutedHere')} />}
    </>
  );
}

function useCameraFullscreen(card: VoiceCard, c: Colors) {
  const t = useT();
  const [fullscreen, setFullscreen] = useState(false);
  useEffect(() => { setFullscreen(false); }, [card.uid, card.camera]);
  if (!card.camera || VoiceVideoView === null) return null;
  return {
    press: () => setFullscreen(true),
    label: `${card.name}, ${t('voice.fullscreen')}`,
    overlay: <>
      <Text pointerEvents="none" style={[styles.stageFull, { color: c.text, backgroundColor: c.background }]}>⛶</Text>
      {fullscreen && <FullscreenVideo uid={card.uid} source="camera" close={() => setFullscreen(false)} />}
    </>,
  };
}

/**
 * Someone on a voice screen: their camera filling the tile, or their avatar in
 * its middle, the border lit while they speak, and their name. Without a
 * client (a native Jitsi call) the avatar keeps its initial.
 */
export function VoiceTile({ c, client, card, width, height, you, onLongPress }: {
  c: Colors; client: RestClient | null; card: VoiceCard; width: number; height: number; you: string; onLongPress?: () => void;
}) {
  const camera = useCameraFullscreen(card, c);
  const border = useVoiceGlow(card.speaking);
  const avatar = Math.round(Math.max(44, Math.min(112, Math.min(width, height) * 0.38)));
  return (
    <Pressable onPress={camera?.press} accessibilityRole={camera ? 'button' : undefined} accessibilityLabel={camera?.label}
      onLongPress={onLongPress} delayLongPress={350}
      style={[styles.tile, { width, height, backgroundColor: c.card, borderColor: c.border }]}>
      {card.camera && VoiceVideoView !== null ? (
        <VoiceVideoView identity={card.uid} source="camera" fit="cover" style={StyleSheet.absoluteFill} />
      ) : (
        <SpeakingAvatar c={c} client={client} uid={card.uid} name={card.name} speaking={card.speaking} size={avatar} radius={avatar / 2} />
      )}
      <Animated.View pointerEvents="none" style={[StyleSheet.absoluteFill, styles.tileGlow, { borderColor: c.online }, border]} />
      <View style={[styles.tag, { backgroundColor: c.background }]}>
        <Text style={[styles.tagName, { color: c.text }]} numberOfLines={1}>
          {card.name}{card.local ? ` (${you})` : ''}
        </Text>
        <VoiceStateIcons card={card} />
      </View>
      {camera?.overlay}
    </Pressable>
  );
}

function shareEnd(t: T, notice: ShareNotice): string {
  switch (notice.why) {
    case 'refused': return t('call.screenUnavailable');
    case 'held': return t('voice.shareHeld');
    case 'localHold': return t('call.shareStoppedForHold');
    case 'taken': return notice.name === null ? t('voice.shareTaken') : t('voice.shareTakenBy', { name: notice.name });
    case 'blank': return t('voice.shareBlank');
    case 'ended': return t('voice.shareEnded');
  }
}

/**
 * One's own shared screen in words, over the call whatever is on the stage:
 * starting, shared, each with the way to stop, or why it ended until it is read.
 */
export function SharingBanner({ c, engine, onStop }: { c: Colors; engine: { sharing?: boolean; pictured?: boolean }; onStop: () => void }) {
  const t = useT();
  const { taken, notice } = useSyncExternalStore(callShare.subscribe, callShare.get);
  useEffect(() => {
    const refused = VoiceNative?.addListener('screenUnavailable', () => callShare.end({ why: 'refused' }));
    const ended = VoiceNative?.addListener('shareEnded', ({ why }) => callShare.end({ why }));
    return () => { refused?.remove(); ended?.remove(); };
  }, []);
  useEffect(() => { void VoiceNative?.shareTaken?.(taken); }, [taken]);
  const share = shareOf(engine, taken);
  if (share === 'off' && notice === null) return null;
  const live = share !== 'off';
  return (
    <View style={[styles.sharing, { backgroundColor: c.card }]} accessibilityLiveRegion="polite">
      <Text style={[styles.sharingText, { color: c.text }]} numberOfLines={3}>
        <InlineIcon name="video-display" /> {share === 'on' ? t('voice.sharing') : live || notice === null ? t('voice.shareStarting') : shareEnd(t, notice)}
      </Text>
      <Pressable onPress={live ? onStop : () => callShare.press()} hitSlop={8} accessibilityRole="button" android_ripple={{ color: c.ripple }}
        style={[styles.sharingStop, { backgroundColor: live ? c.errorCard : c.background }]}>
        <Text style={[styles.sharingStopText, { color: live ? c.errorText : c.text }]}>{live ? t('voice.stopScreen') : t('voice.shareRead')}</Text>
      </Pressable>
    </View>
  );
}

function FullscreenVideo({ uid, source, close, zoomAspect, outline }: { outline?: string; uid: string; source: 'screen' | 'camera'; close: () => void; zoomAspect?: number }) {
  const t = useT();
  useEffect(() => {
    void VoiceNative?.followRotation?.(true);
    return () => void VoiceNative?.followRotation?.(false);
  }, []);
  if (VoiceVideoView === null) return null;
  return (
    <Modal visible transparent={false} animationType="fade" statusBarTranslucent navigationBarTranslucent
      supportedOrientations={['portrait', 'landscape']} onRequestClose={close}>
      {zoomAspect !== undefined ? (
        <ShareZoom key={uid} aspect={zoomAspect} close={close}>
          <VoiceVideoView identity={uid} source={source} fit="contain" style={StyleSheet.absoluteFill} />
        </ShareZoom>
      ) : (
        <Pressable style={[styles.fullscreen, outline !== undefined && { borderWidth: 3, borderColor: outline }]} onPress={close} accessibilityRole="button" accessibilityLabel={t('voice.exitFullscreen')}>
          <VoiceVideoView identity={uid} source={source} fit="contain" style={StyleSheet.absoluteFill} />
        </Pressable>
      )}
    </Modal>
  );
}

/**
 * A shared screen on a stage that goes full screen at a tap, the people in a
 * narrow column at its right, cameras as thumbnails.
 */
export function ScreenStage({ c, client, sharer, cards, press, zoomAspect, liveUid }: {
  liveUid?: string;
  zoomAspect?: number;
  c: Colors; client: RestClient | null; sharer: VoiceCard; cards: VoiceCard[]; press?: (card: VoiceCard) => (() => void) | undefined;
}) {
  const t = useT();
  const [fullscreen, setFullscreen] = useState(false);
  const [pictured, setPictured] = useState(false);
  const live = liveUid === sharer.uid;
  if (VoiceVideoView === null) return null;
  return (
    <>
      <View style={styles.shareRow}>
        <Pressable style={[styles.stage, { backgroundColor: c.deepCard, borderColor: c.border }, live && { borderWidth: 3, borderColor: c.alert }]} onPress={() => setFullscreen(true)}
          accessibilityRole="button" accessibilityLabel={t('voice.fullscreen')}>
          <VoiceVideoView identity={sharer.uid} source="screen" fit="contain" style={StyleSheet.absoluteFill}
            onPicture={event => setPictured(event.nativeEvent.shown)} />
          {!pictured && !sharer.local && (
            <View pointerEvents="none" style={[StyleSheet.absoluteFill, styles.stageWaiting]} accessibilityLiveRegion="polite">
              <Text style={[styles.stageWaitingText, { color: c.secondaryText }]}>{t('voice.screenWaiting', { name: sharer.name })}</Text>
            </View>
          )}
          <Text style={[styles.stageLabel, { color: c.text, backgroundColor: c.background }]} numberOfLines={1}>
            <InlineIcon name="video-display" /> {t('voice.screenOf', { name: sharer.name })}
          </Text>
          <Text style={[styles.stageFull, { color: c.text, backgroundColor: c.background }]}>⛶</Text>
        </Pressable>
        <ScrollView style={styles.strip} contentContainerStyle={styles.stripContent} showsVerticalScrollIndicator={false}>
          {cards.map(card => <MiniCard key={card.uid} c={c} client={client} card={card} screen={card.screen && card.uid !== sharer.uid} live={card.uid === liveUid} onLongPress={press?.(card)} />)}
        </ScrollView>
      </View>
      {fullscreen && <FullscreenVideo uid={sharer.uid} source="screen" outline={live ? c.alert : undefined} zoomAspect={zoomAspect} close={() => setFullscreen(false)} />}
    </>
  );
}

/** Someone beside a shared screen: their own screen when it is not the one on the stage, a small camera, or the avatar, and the name. */
function MiniCard({ c, client, card, screen, live, onLongPress }: { live: boolean; c: Colors; client: RestClient | null; card: VoiceCard; screen: boolean; onLongPress?: () => void }) {
  const camera = useCameraFullscreen(card, c);
  const border = useVoiceGlow(card.speaking);
  return (
    <Pressable onPress={camera?.press} accessibilityRole={camera ? 'button' : undefined} accessibilityLabel={camera?.label}
      onLongPress={onLongPress} delayLongPress={350} style={[styles.mini, { backgroundColor: c.card, borderColor: c.border }]}>
      <Animated.View pointerEvents="none" style={[StyleSheet.absoluteFill, styles.miniGlow, { borderColor: c.online }, border]} />
      {(screen || card.camera) && VoiceVideoView !== null ? (
        <View style={[styles.miniCamera, screen && live && { borderWidth: 3, borderColor: c.alert }]}>
          <VoiceVideoView identity={card.uid} source={screen ? 'screen' : 'camera'} fit={screen ? 'contain' : 'cover'} style={StyleSheet.absoluteFill} />
        </View>
      ) : (
        <SpeakingAvatar c={c} client={client} uid={card.uid} name={card.name} speaking={card.speaking} size={44} radius={22} />
      )}
      <Text style={[styles.miniName, { color: c.text }]} numberOfLines={1}>{card.name}</Text>
      {camera?.overlay}
    </Pressable>
  );
}

/** Microphone, sound and leave: the panel and the voice screen share them. */
export function VoiceControls({ c, size = 'small' }: { c: Colors; size?: 'small' | 'large' }) {
  const voice = useVoice();
  const controller = useVoiceController();
  const router = useRouter();
  const t = useT();
  if (!controller || voice.phase === 'idle') return null;
  const muted = !voice.microphone || voice.deafened;
  return (
    <View style={[styles.controls, size === 'large' && styles.controlsLarge]}>
      <ControlButton c={c} label={muted ? t('voice.unmute') : t('voice.mute')} icon={muted ? 'microphone-disabled' : 'audio-input-microphone'} active={muted}
        onPress={() => void controller.setMicrophone(muted)} />
      <Pressable onPress={() => router.push('/voice/menu')} hitSlop={6} accessibilityRole="button" accessibilityLabel={t('voice.menu')}
        android_ripple={{ color: c.ripple, borderless: true }} style={[styles.menuButton, { backgroundColor: c.card }]}>
        <Icon name="pan-up" size={14} color={c.secondaryText} />
      </Pressable>
      <ControlButton c={c} label={voice.deafened ? t('voice.undeafen') : t('voice.deafen')} icon={voice.deafened ? 'audio-volume-muted' : 'audio-headphones'} active={voice.deafened}
        onPress={() => void controller.setDeafened(!voice.deafened)} />
      {size === 'large' && (
        <ControlButton c={c} label={voice.camera ? t('voice.cameraOff') : t('voice.camera')} icon="camera-web" active={voice.camera}
          onPress={() => void toggleCamera(controller, voice.camera, t)} />
      )}
      {size === 'large' && (
        <ControlButton c={c} label={voice.sharing ? t('voice.stopScreen') : t('voice.shareScreen')} icon="video-display" active={voice.sharing}
          onPress={() => void toggleScreen(controller, voice.sharing, t)} />
      )}
      {size === 'large' && voice.routes.includes('speaker') && (
        <ControlButton c={c} label={t('voice.speaker')} icon="audio-volume-high" active={voice.route === 'speaker'}
          onPress={() => void controller.setRoute(voice.route === 'speaker' ? (voice.routes.find(r => r !== 'speaker') ?? 'earpiece') : 'speaker')} />
      )}
      <ControlButton c={c} label={t('voice.leave')} icon="call-stop" danger onPress={() => void controller.leave()} />
    </View>
  );
}

async function toggleCamera(controller: VoiceController, on: boolean, t: T): Promise<void> {
  if (on) return controller.setCamera(false);
  if (Platform.OS === 'android' && await PermissionsAndroid.request(PermissionsAndroid.PERMISSIONS.CAMERA) !== PermissionsAndroid.RESULTS.GRANTED) {
    notify(t('voice.cameraDenied'));
    return;
  }
  await controller.setCamera(true);
}

async function toggleScreen(controller: VoiceController, on: boolean, t: T): Promise<void> {
  if (on) return controller.stopScreen();
  callShare.press();
  try {
    await controller.shareScreen();
  } catch (error) {
    notify((error as { code?: unknown })?.code === 'screen_taken' ? t('voice.screenTaken') : t('voice.joinFailed'));
  }
}

/** "Voice connected · room": at the foot of the room list while a session lives. */
export function VoiceBar({ c, title }: { c: Colors; title: (rid: string) => string }) {
  const voice = useVoice();
  const router = useRouter();
  const t = useT();
  if (voice.phase === 'idle' || voice.room === null) return null;
  const rid = voice.room;
  const status = voice.phase === 'connected' ? t('voice.connected') : voice.phase === 'reconnecting' ? t('voice.reconnecting') : t('voice.connecting');
  return (
    <View style={[styles.bar, { backgroundColor: c.deepCard, borderTopColor: c.softBorder }]}>
      <Pressable
        style={styles.barText}
        accessibilityRole="button"
        onPress={() => router.push({ pathname: '/voice/[rid]', params: { rid, title: title(rid), ...(voice.direct ? { direct: '1' } : {}) } })}
      >
        <Text style={[styles.barStatus, { color: voice.phase === 'connected' ? c.online : c.dimmed }]} numberOfLines={1}>
          <InlineIcon name="network-wireless-signal-good" /> {status}
        </Text>
        <Text style={[styles.barRoom, { color: c.dimmed }]} numberOfLines={1}>{title(rid)}</Text>
      </Pressable>
      <VoiceControls c={c} />
    </View>
  );
}

/**
 * Rings, app-wide: feeds the outgoing call's outcome to the controller, rings
 * an incoming call while the app is open (the push rings it otherwise), and
 * says why a session ended without the user. Mounted once, in `_layout`.
 */
export function VoiceRingHost() {
  const c = useColors();
  const controller = useVoiceController();
  const voice = useVoice();
  const live = useLive();
  const sync = useSync();
  const chat = sync.phase === 'ready' ? sync.provider.native?.chat : undefined;
  const t = useT();
  const { state } = useSession();
  const rings = live?.rings ?? NO_RINGS;
  const me = state.phase === 'connected' ? state.session.userId : null;
  useEffect(() => { controller?.observeRings(rings); }, [controller, rings]);
  useEffect(() => {
    if (voice.ended === 'moved') notify(t('voice.moved'));
    else if (voice.ended === 'removed') notify(t('voice.removed'));
    else if (voice.ended === 'lost') notify(t('voice.lost'));
  }, [voice.ended, t]);
  const [system, setSystem] = useState<string | null>(null);
  useEffect(() => {
    if (Platform.OS !== 'ios' || !VoiceNative) return;
    const sub = VoiceNative.addListener('systemRing', ({ id }) => setSystem(id));
    void VoiceNative.systemRing?.().then((id) => { if (id) setSystem(id); }, () => {});
    return () => sub.remove();
  }, []);
  const incoming = useMemo(() => rings.find(r => r.id !== system && r.callee.id === me && r.state === 'ringing' && voice.room !== r.room_id) ?? null, [rings, me, voice.room, system]);
  useEffect(() => {
    if (!incoming || !VoiceNative) return;
    // The app shows the call: the system ring of the same call stops.
    void VoiceNative.dismissRing(incoming.id);
    // Do not disturb: the prompt shows, silently, as the server rings no device.
    let ringing = false, gone = false;
    void (chat ? chat.ownProfile().then((own) => quietNow(own.preferences, new Date()), () => false) : Promise.resolve(false)).then((quiet) => {
      if (gone || quiet || !VoiceNative) return;
      ringing = true;
      void VoiceNative.ringtone(true);
    });
    return () => { gone = true; if (ringing) void VoiceNative?.ringtone(false); };
  }, [incoming, chat]);
  const router = useRouter();
  if (!controller || !incoming) return null;
  const caller = incoming.caller.display_name || incoming.caller.username;
  const answer = async () => {
    router.push({ pathname: '/voice/[rid]', params: { rid: incoming.room_id, title: caller, direct: '1' } });
    const microphone = await microphoneAllowed();
    try {
      await controller.accept(incoming, { title: caller, microphone, direct: true, link: state.phase === 'connected' ? nativeRoomPermalink(state.session, incoming.room_id) : null });
    } catch (error) {
      Alert.alert(t('voice.title'), refusal(t, error), undefined, dismissible());
    }
  };
  return (
    <IncomingCallPrompt c={c} client={state.phase === 'connected' ? state.client : null} callerId={incoming.caller.id} caller={caller}
      onAccept={() => void answer()} onDecline={() => void controller.decline(incoming.id).catch(() => {})} />
  );
}

/**
 * The incoming call card over a scrim, with the caller's avatar, Decline and
 * Accept. The scrim and Back leave it ringing until an explicit response or
 * remote cancellation, expiry or account teardown removes the active ring.
 */
export function IncomingCallPrompt({ c, client, callerId, caller, label, waiting, declineOnly, onAccept, onDecline }: {
  label?: string; waiting?: boolean; declineOnly?: boolean;
  c: Colors; client: RestClient | null; callerId: string; caller: string;
  onAccept: () => void; onDecline: () => void;
}) {
  const t = useT();
  const insets = useSafeAreaInsets();
  if (waiting) return (
    <View style={[styles.waitingCall, { top: insets.top + 8, backgroundColor: c.deepCard, borderColor: c.border }]}>
      <Text numberOfLines={1} style={[styles.incomingName, { color: c.text }]}>{caller}</Text>
      <View style={styles.waitingActions}>
        <Pressable accessibilityRole="button" onPress={onDecline} style={[styles.waitingButton, { backgroundColor: c.danger }]}>
          <Text style={{ color: c.onAccent }}>{t('voice.decline')}</Text>
        </Pressable>
        {!declineOnly && <Pressable accessibilityRole="button" onPress={onAccept} style={[styles.waitingButton, { backgroundColor: c.online }]}>
          <Text style={{ color: c.onAccent }}>{t('voice.endAndAnswer')}</Text>
        </Pressable>}
      </View>
    </View>
  );
  return (
    <Modal transparent animationType="fade" statusBarTranslucent onRequestClose={() => {}}>
      <View style={styles.scrim}>
        <View style={[styles.incoming, { backgroundColor: c.deepCard, borderColor: c.border }]} onStartShouldSetResponder={() => true}>
          {client !== null && (
            <SpeakingAvatar c={c} client={client} uid={callerId} name={caller} speaking size={84} radius={28} />
          )}
          <Text style={[styles.incomingName, { color: c.text }]} numberOfLines={1}>{caller}</Text>
          <Text style={[styles.incomingLabel, { color: c.dimmed }]}>{label ?? t('voice.incoming')}</Text>
          <View style={styles.incomingActions}>
            <Pressable accessibilityRole="button" accessibilityLabel={t('voice.decline')} onPress={onDecline}
              style={[styles.answer, { backgroundColor: c.danger }]}>
              <Icon name="call-stop" size={28} color={c.onAccent} />
            </Pressable>
            {!declineOnly && <Pressable accessibilityRole="button" accessibilityLabel={t('voice.accept')} onPress={onAccept}
              style={[styles.answer, { backgroundColor: c.online }]}>
              <Icon name="call-start" size={28} color={c.onAccent} />
            </Pressable>}
          </View>
        </View>
      </View>
    </Modal>
  );
}
const NO_RINGS: VoiceRing[] = [];

const styles = StyleSheet.create({
  waitingCall: { position: 'absolute', left: 12, right: 12, padding: 12, gap: 10, borderRadius: 16, borderWidth: 1, elevation: 8 },
  waitingActions: { flexDirection: 'row', flexWrap: 'wrap', gap: 12, justifyContent: 'center' },
  waitingButton: { minHeight: 44, justifyContent: 'center', paddingHorizontal: 16, borderRadius: 22 },
  tile: { borderRadius: 20, borderWidth: 1, overflow: 'hidden', alignItems: 'center', justifyContent: 'center' },
  tileGlow: { borderRadius: 20, borderWidth: 3, zIndex: 1 },
  tag: { position: 'absolute', left: 8, bottom: 8, maxWidth: '85%', flexDirection: 'row', alignItems: 'center', gap: 4, paddingHorizontal: 8, paddingVertical: 3, borderRadius: 8, opacity: 0.85 },
  tagName: { fontFamily: FONTS.bodyStrong, fontSize: 13, flexShrink: 1 },
  shareRow: { flex: 1, flexDirection: 'row', gap: 10, padding: 12 },
  stage: { flex: 1, borderRadius: 18, borderWidth: 1, overflow: 'hidden' },
  strip: { width: 92, flexGrow: 0 },
  stripContent: { gap: 10 },
  mini: { alignItems: 'center', gap: 6, paddingVertical: 10, paddingHorizontal: 6, borderRadius: 16, borderWidth: 1, overflow: 'hidden' },
  miniGlow: { borderRadius: 16, borderWidth: 2, zIndex: 1 },
  miniCamera: { width: 78, height: 58, borderRadius: 10, overflow: 'hidden' },
  miniName: { fontFamily: FONTS.bodyStrong, fontSize: 11, maxWidth: '100%' },
  stageWaiting: { alignItems: 'center', justifyContent: 'center', padding: 24 },
  stageWaitingText: { fontFamily: FONTS.bodyBold, fontSize: 14, textAlign: 'center' },
  stageLabel: { position: 'absolute', left: 10, bottom: 10, paddingHorizontal: 8, paddingVertical: 3, borderRadius: 8, fontFamily: FONTS.bodyBold, fontSize: 12, opacity: 0.85 },
  stageFull: { position: 'absolute', right: 10, top: 10, paddingHorizontal: 8, paddingVertical: 2, borderRadius: 8, fontSize: 16, opacity: 0.85 },
  fullscreen: { flex: 1, backgroundColor: '#000000' },
  sharing: { flexDirection: 'row', alignItems: 'center', gap: 12, marginHorizontal: 12, marginTop: 12, paddingLeft: 14, paddingRight: 8, paddingVertical: 8, borderRadius: 12 },
  sharingText: { flex: 1, fontFamily: FONTS.bodyBold, fontSize: 14 },
  sharingStop: { minHeight: 40, justifyContent: 'center', borderRadius: 20, paddingHorizontal: 14, overflow: 'hidden' },
  sharingStopText: { fontFamily: FONTS.bodyStrong, fontSize: 14 },
  occupants: { paddingLeft: 72, paddingRight: 16, paddingBottom: 6, gap: 2 },
  occupant: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  occupantName: { fontFamily: FONTS.bodyBold, fontSize: 13, flexShrink: 1 },
  controls: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  controlsLarge: { gap: 16, justifyContent: 'center' },
  control: { width: 42, height: 42, borderRadius: 21, alignItems: 'center', justifyContent: 'center', overflow: 'hidden' },
  menuButton: { width: 26, height: 42, borderRadius: 13, alignItems: 'center', justifyContent: 'center', overflow: 'hidden', marginLeft: -4 },
  bar: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingHorizontal: 14, paddingVertical: 8, borderTopWidth: 1 },
  barText: { flex: 1, gap: 1 },
  barStatus: { fontFamily: FONTS.bodyStrong, fontSize: 13 },
  barRoom: { fontFamily: FONTS.body, fontSize: 12 },
  scrim: { flex: 1, backgroundColor: 'rgba(0,0,0,0.55)', alignItems: 'center', justifyContent: 'center', padding: 24 },
  incoming: { width: '100%', maxWidth: 360, borderRadius: 28, borderWidth: 1, alignItems: 'center', padding: 28, gap: 10 },
  incomingName: { fontFamily: FONTS.titleStrong, fontSize: 22 },
  incomingLabel: { fontFamily: FONTS.body, fontSize: 14 },
  incomingActions: { flexDirection: 'row', gap: 48, marginTop: 18 },
  answer: { width: 64, height: 64, borderRadius: 32, alignItems: 'center', justifyContent: 'center' },
});
