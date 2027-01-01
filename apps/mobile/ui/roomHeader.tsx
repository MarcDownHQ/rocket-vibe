/**
 * Room screen header: back, tile, name, peer presence (DM), call, search,
 * sync bar.
 *
 * Moved as is from `app/room/[rid].tsx` (workstream 14): props only, no
 * coupling with the list engine; the screen file mixed three
 * responsibilities over 1,400 lines.
 */

import { useRouter } from 'expo-router';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Alert, FlatList, Modal, Pressable, StyleSheet, Text, View } from 'react-native';
import { dismissible } from './alerts.ts';

import type { rooms } from '../db/schema.ts';
import { callContext, callMembers, startConference, probeCallAvailable } from '../lib/call.ts';
import type { PresenceStatus } from '../lib/presence.ts';
import { openProfileCard } from '../lib/profilePreload.ts';
import type { RestClient } from '../lib/rest.ts';
import { useActivity } from './activity.ts';
import { useE2EUnlocked } from './e2e.ts';
import { useT } from './i18n.ts';
import { roomTitle, useDisplayNames } from './identityStore.ts';
import { RoomAvatar, SyncBar } from './kit.tsx';
import { PRESENCE_KEYS, presenceColors } from './presence.ts';
import { useSync } from './sync.tsx';
import { type Colors, FONTS } from './theme.ts';
import { Tappable } from './tappable.tsx';
import { Icon, InlineIcon } from './icon.tsx';
import {CryptoNative} from '../modules/crypto-native/index.ts';
import { useJoinVoice, useVoice } from './voice.tsx';

type RoomRow = typeof rooms.$inferSelect;

/** Room header: back, tile, name, peer presence (DM), search. */
export function RoomHeader({
  c,
  rid,
  room,
  client,
  membership,
  dmStatus,
  insetTop,
  onBack,
  onSearch,
  onMarked,
  onThreads,
  onNotes,
  availableMessageActions = true,
  privateSearch = false,
}: {
  c: Colors;
  rid: string;
  room: RoomRow | undefined;
  client: RestClient;
  membership?:string|null;
  dmStatus: PresenceStatus | null;
  insetTop: number;
  onBack: () => void;
  onSearch: () => void;
  /** Opens the room's pinned and starred messages. */
  onMarked: () => void;
  /** Opens the room's thread list, where the provider has one. */
  onThreads: () => void;
  /** Opens the room's notes, where the provider keeps them. */
  onNotes: () => void;
  availableMessageActions?: boolean;
  /** An encrypted room is searched on the device, whatever the server offers. */
  privateSearch?: boolean;
}) {
  const shownNames = useDisplayNames();
  const name = room ? roomTitle(room, shownNames) : '…';
  const isDM = room?.type === 'd';
  // History loading (opening) and room catch-up (reconnection) light up the
  // bar: same `rid` scope as the fetch wrapped by the screen.
  const syncing = useActivity(rid);
  const router = useRouter();
  const t = useT();
  const sync = useSync();
  const capabilities = sync.phase === 'ready' ? sync.capabilities : null;
  const unlocked = useE2EUnlocked(sync.phase === 'ready' ? sync.e2e : null);
  // Vibez: every room calls through its voice session (a DM rings).
  // Encrypted rooms wait for end-to-end encrypted voice.
  const joinVoice = useJoinVoice();
  const voice = useVoice();
  const voiceCall = capabilities?.voice === true && room !== undefined && !room.encrypted;
  const inVoice = voice.room === rid && voice.phase !== 'idle';

  // Video conference availability: hides the button where no provider is
  // configured (local Docker), shows it on the target (Jitsi).
  const scope=useMemo(()=>({client,rid,membership}),[client,rid,membership]);
  const [availability,setAvailability]=useState<{scope:typeof scope;available:boolean}|null>(null);
  const callAvailable=capabilities?.videoCall!==false && availability?.scope===scope && availability.available;
  const visible=useRef<typeof scope|null>(scope);
  useEffect(()=>{visible.current=scope;return()=>{if(visible.current===scope)visible.current=null;};},[scope]);
  const [callInFlight,setCallInFlight]=useState<typeof scope|null>(null);
  const starting=callInFlight===scope;
  useEffect(() => {
    if (capabilities?.videoCall === false) return;
    let alive = true;
    void probeCallAvailable(client,rid,membership).then((ok) => {
      if (alive) setAvailability({scope,available:ok});
    });
    return () => {
      alive = false;
    };
  }, [client,rid,membership,room?.readOnly,capabilities?.videoCall,scope]);

  const [picker, setPicker] = useState<{ scope: typeof scope; people: CallPerson[] } | null>(null);
  const startCall = useCallback((members?: string[]) => {
    if (starting || visible.current !== scope) return;
    const alive=()=>visible.current===scope;
    setCallInFlight(scope);
    void (async () => {
      try {
        if (client.kind === 'whatsapp' && rid.endsWith('@g.us') && !members) {
          const people = await callMembers(client, rid);
          if (alive()) setPicker({ scope, people });
          return;
        }
        const callId = client.kind === 'teams' ? rid : await startConference(client, rid,{membership,alive},members);
        if (alive()) router.push({ pathname: '/call/[callId]', params: {
          callId, title: name, rid, account: callContext(client),
          ...(client.kind === 'teams' ? { placing: '1' } : {}),
          ...(membership == null ? {} : { adhesion: membership }),
        } });
      } catch {
        if(alive())Alert.alert(t('room.callTitle'), t('room.callStartFailed'), undefined, dismissible());
      } finally {
        if(alive())setCallInFlight(null);
      }
    })();
  }, [starting, client, rid, router, name, t,membership,scope]);

  return (
    <View style={[styles.header, { paddingTop: insetTop + 6, borderBottomColor: c.softBorder }]}>
      <Pressable onPress={onBack} hitSlop={10} accessibilityRole="button" accessibilityLabel={t('room.back')}>
        <Text style={[styles.back, { color: c.purple }]}>‹</Text>
      </Pressable>
      {/* The name (and avatar) open the profile: the PEER's for a DM (targeted by
          `dmOtherUid`, a DM's `name` is null locally), the room's otherwise. */}
      <View style={styles.headerWrapper}>
        <Tappable
          disabled={capabilities?.roomInfo === false}
          onPress={() =>
            isDM && capabilities?.profile !== false && room?.dmOtherUid != null
              ? void openProfileCard({ uid: room.dmOtherUid, dm: rid, ...(room.encrypted && CryptoNative && sync.phase==='ready' && sync.provider.native?.chat.capabilities?.e2ee ? {cryptoRoom:rid} : {}) })
              : router.push({ pathname: '/room-info', params: { rid } })
          }
          android_ripple={{ color: c.ripple, borderless: false }}
          style={styles.headerSheet}
          accessibilityRole="button"
          accessibilityLabel={t('room.conversationInfo')}
        >
        <RoomAvatar
          c={c}
          name={name}
          type={room?.type}
          encrypted={room?.encrypted ?? false}
          encryptedUnlocked={unlocked}
          rid={room?.rid}
          dmOtherUid={room?.dmOtherUid}
          avatarEtag={room?.avatarEtag}
          client={client}
          size={34}
          radius={12}
        />
        <View style={styles.headerBlock}>
          <Text
            style={[styles.headerName, { color: c.text }]}
            numberOfLines={1}
            accessibilityLabel={room?.encrypted === true ? `${t('home.encryptedRoom')}, ${name}` : undefined}
          >
            {room?.encrypted === true && <InlineIcon name="channel-secure" style={styles.encryptedHeaderBadge} spaced />}
            {name}
          </Text>
          {isDM && dmStatus !== null && (
            <Text
              style={[styles.headerSub, { color: presenceColors(c)[dmStatus] }]}
              numberOfLines={1}
            >
              {t(PRESENCE_KEYS[dmStatus])}
            </Text>
          )}
          </View>
        </Tappable>
      </View>
      {voiceCall && (
        <Tappable
          onPress={() => void joinVoice(rid, name, isDM && !(inVoice && voice.participants.some(p => !p.local)), isDM)}
          hitSlop={8}
          android_ripple={{ color: c.ripple, borderless: true }}
          accessibilityRole="button"
          accessibilityLabel={inVoice ? t('voice.inCall') : t('voice.startCall')}
        >
          <Icon
            name={inVoice ? 'audio-volume-high' : 'call-start'}
            color={inVoice ? c.online : c.secondaryText}
            style={styles.headerIcon}
          />
        </Tappable>
      )}
      {picker?.scope === scope && (
        <GroupVideoPicker c={c} people={picker.people} close={() => setPicker(null)}
          call={members => { setPicker(null); startCall(members); }} />
      )}
      {callAvailable && (
        <Tappable
          onPress={() => startCall()}
          disabled={starting}
          hitSlop={8}
          android_ripple={{ color: c.ripple, borderless: true }}
          accessibilityRole="button"
          accessibilityLabel={t('room.startCall')}
          style={({ pressed }) => ({ opacity: pressed || starting ? 0.5 : 1 })}
        >
          <Icon name="camera-video" color={c.secondaryText} style={styles.headerIcon} />
        </Tappable>
      )}
      {sync.phase === 'ready' && sync.actions.listThreads !== undefined && availableMessageActions && (
        <Tappable
          onPress={onThreads}
          hitSlop={8}
          android_ripple={{ color: c.ripple, borderless: true }}
          accessibilityRole="button"
          accessibilityLabel={t('room.threads')}
        >
          <Icon name="chat-message-new" color={c.secondaryText} style={styles.headerIcon} />
        </Tappable>
      )}
      {/* An encrypted room's notes would sit in clear on the server. */}
      {sync.phase === 'ready' && capabilities?.notes === true && sync.actions.roomNotes !== undefined && room !== undefined && !room.encrypted && (
        <Tappable
          onPress={onNotes}
          hitSlop={8}
          android_ripple={{ color: c.ripple, borderless: true }}
          accessibilityRole="button"
          accessibilityLabel={t('notes.title')}
        >
          <Icon name="text-x-generic" color={c.secondaryText} style={styles.headerIcon} />
        </Tappable>
      )}
      {/* A server without pins or stars (WhatsApp) has no marked messages to list. */}
      {capabilities?.marks !== false && <Tappable
        onPress={onMarked}
        disabled={!availableMessageActions}
        hitSlop={8}
        android_ripple={{ color: c.ripple, borderless: true }}
        accessibilityRole="button"
        accessibilityLabel={t('room.marked')}
      >
        <Icon name="view-pin" color={c.secondaryText} style={styles.headerIcon} />
      </Tappable>}
      <Tappable
        onPress={onSearch}
        disabled={!privateSearch && (!availableMessageActions || capabilities?.search === false)}
        hitSlop={8}
        android_ripple={{ color: c.ripple, borderless: true }}
        accessibilityRole="button"
        accessibilityLabel={t('common.search')}
      >
        <Icon name="system-search" color={c.secondaryText} style={styles.headerIcon} />
      </Tappable>
      <SyncBar c={c} active={syncing} />
    </View>
  );
}

const styles = StyleSheet.create({
  header: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 11,
    paddingHorizontal: 14,
    paddingBottom: 10,
    borderBottomWidth: 1,
  },
  back: { fontFamily: FONTS.title, fontSize: 26, paddingRight: 2 },
  // Reproduces the geometry avatar + block had as direct children of the
  // header (row, same gap, flex): the Pressable is transparent. The radius
  // lives on the WRAPPER: only a parent's clip (`overflow`) cuts the ripple;
  // borderRadius on the Pressable is ignored by the ripple mask under Fabric.
  // The wrapper carries the header's flex.
  headerWrapper: { flex: 1, minWidth: 0, borderRadius: 12, overflow: 'hidden' },
  headerSheet: { flexDirection: 'row', alignItems: 'center', gap: 11 },
  headerBlock: { flex: 1, minWidth: 0 },
  headerName: { fontFamily: FONTS.title, fontSize: 16 },
  encryptedHeaderBadge: { fontSize: 12 },
  headerSub: { fontFamily: FONTS.bodyBold, fontSize: 11 },
  headerIcon: { paddingHorizontal: 6 },
});

type CallPerson = { jid: string; name: string };

function GroupVideoPicker({ c, people, close, call }: {
  c: Colors; people: CallPerson[]; close: () => void; call: (ids: string[]) => void;
}) {
  const t = useT();
  const [chosen, setChosen] = useState<string[]>([]);
  const [all, setAll] = useState(people.length <= 31);
  const disabled = !all && !chosen.length;
  return (
    <Modal transparent animationType="fade" onRequestClose={close}>
      <View style={{ flex: 1, justifyContent: 'center', padding: 24 }}>
        <Pressable onPress={close} accessibilityLabel={t('common.cancel')} style={[StyleSheet.absoluteFill, { backgroundColor: '#0009' }]} />
        <View style={{ backgroundColor: c.card, maxHeight: '80%', borderRadius: 22, padding: 20, gap: 12 }}>
          <Text style={{ color: c.text, fontSize: 20, fontWeight: '700' }}>{t('room.groupVideo')}</Text>
          <Text style={{ color: c.secondaryText }}>{t('room.chooseCallMembers')}</Text>
          <FlatList data={people} keyExtractor={person => person.jid} extraData={chosen}
            renderItem={({ item }) => {
              const checked = chosen.includes(item.jid);
              const full = !checked && chosen.length >= 31;
              return (
                <Pressable accessibilityRole="checkbox" accessibilityState={{ checked, disabled: full }} disabled={full}
                  onPress={() => { setAll(false); setChosen(ids => ids.includes(item.jid) ? ids.filter(id => id !== item.jid) : [...ids, item.jid]); }}
                  style={{ flexDirection: 'row', alignItems: 'center', paddingVertical: 13, gap: 12, opacity: full ? 0.45 : 1 }}>
                  <Text style={{ color: checked ? c.purple : c.secondaryText, fontSize: 20 }}>{checked ? '☑' : '☐'}</Text>
                  <Text numberOfLines={1} style={{ color: c.text, flex: 1 }}>{item.name || item.jid}</Text>
                </Pressable>
              );
            }} />
          <Pressable accessibilityRole="button" disabled={disabled} onPress={() => call(all ? people.map(p => p.jid) : chosen)}
            style={{ backgroundColor: c.purple, opacity: disabled ? 0.45 : 1, padding: 14, borderRadius: 14 }}>
            <Text style={{ color: '#fff', textAlign: 'center', fontWeight: '700' }}>
              {all ? t('room.callGroup') : t('room.callSelected', { n: chosen.length })}
            </Text>
          </Pressable>
          <Pressable accessibilityRole="button" onPress={close} style={{ padding: 10 }}>
            <Text style={{ color: c.secondaryText, textAlign: 'center' }}>{t('common.cancel')}</Text>
          </Pressable>
        </View>
      </View>
    </Modal>
  );
}
