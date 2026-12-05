/**
 * A room's "Media and files": images and videos in a grid, everything else in
 * a list, newest first. Read page by page from the server where the provider
 * lists a room's files (`ProviderActions.roomFiles`), from the stored messages
 * otherwise and in an encrypted room, whose server holds only ciphertext.
 * Opening goes through the timeline's own attachment layer: the image viewer,
 * the video modal, the audio player, and download or share for a file.
 */

import { and, eq, isNotNull } from 'drizzle-orm';
import { Redirect, Stack, useLocalSearchParams } from 'expo-router';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ActivityIndicator, FlatList, Image, StyleSheet, Text, useWindowDimensions, View } from 'react-native';

import type { LocalDatabase } from '../db/client.ts';
import { messages, rooms } from '../db/schema.ts';
import { downloadResolverFor } from '../lib/downloadResolver.ts';
import { attachmentEncryption, type FileEncryption } from '../lib/e2e/crypto.ts';
import { ROOM_FILES_UNAVAILABLE, type ProviderActions, type RoomFile, type RoomFilePage } from '../lib/provider.ts';
import type { RestClient } from '../lib/rest.ts';
import { appendFiles, isMedia, localRoomFiles } from '../lib/roomFiles.ts';
import { protectedFileUrl } from '../lib/upload.ts';
import { decryptedFile } from '../ui/attachment.ts';
import { offerDownloadOrShare } from '../ui/attachmentActions.ts';
import { formatSize } from '../ui/attachmentPreview.tsx';
import { AudioPlayer } from '../ui/audioPlayer.tsx';
import { useAuthorizedUri } from '../ui/authorizedImage.ts';
import { useDayFormatter, useT } from '../ui/i18n.ts';
import { Icon, type IconName } from '../ui/icon.tsx';
import { useImageViewer } from '../ui/imageViewer.tsx';
import { useCoalescedLiveQuery } from '../ui/liveQuery.ts';
import type { TranslateFn } from '../ui/messages.ts';
import { useSession } from '../ui/session.tsx';
import { useSync } from '../ui/sync.tsx';
import { Tappable } from '../ui/tappable.tsx';
import { type Colors, FONTS, LIST_PRESS_DELAY, useColors } from '../ui/theme.ts';
import { notify } from '../ui/toast.tsx';
import { TransferBar } from '../ui/transferBar.tsx';
import { VideoModal } from '../ui/videoPlayer.tsx';

type Tab = 'media' | 'files';

type ListState =
  | { phase: 'loading' }
  | { phase: 'error' }
  | { phase: 'ready'; files: RoomFile[]; next: string | null; more: boolean; failed: boolean };

const COLUMNS = 3;
const GAP = 2;
/** Pages read on their own while the shown tab has fewer items than this. */
const FILL = 24;
const AUTO_PAGES = 3;
/** Above this, an encrypted medium is not decrypted for a thumbnail (as in the timeline). */
const PREVIEW_MAX = 25 * 1024 * 1024;

export default function RoomMediaScreen() {
  const { rid } = useLocalSearchParams<{ rid: string }>();
  const { state } = useSession();
  const sync = useSync();
  const c = useColors();
  const t = useT();
  if (state.phase === 'disconnected') return <Redirect href="/login" />;
  if (state.phase !== 'connected' || sync.phase !== 'ready' || typeof rid !== 'string') {
    return (
      <View style={[styles.center, { backgroundColor: c.background }]}>
        <Stack.Screen options={{ title: t('roomMedia.title') }} />
        <ActivityIndicator />
      </View>
    );
  }
  return <Gallery key={JSON.stringify(sync.provider.identity) + rid} c={c} client={state.client} actions={sync.actions} base={sync.base} rid={rid} />;
}

function Gallery({ c, client, actions, base, rid }: { c: Colors; client: RestClient; actions: ProviderActions; base: LocalDatabase; rid: string }) {
  const t = useT();
  const { data: roomRows } = useCoalescedLiveQuery(base.select({ encrypted: rooms.encrypted }).from(rooms).where(eq(rooms.rid, rid)), [rid]);
  const known = roomRows !== undefined;
  const encrypted = roomRows?.[0]?.encrypted === true;
  const [fallback, setFallback] = useState(false);
  const listing = known && !encrypted && !fallback ? actions.roomFiles : undefined;
  const [tab, setTab] = useState<Tab>('media');
  const [attempt, setAttempt] = useState(0);
  const request = `${listing === undefined ? 'local' : 'remote'}:${attempt}`;
  const [stored, setStored] = useState<{ request: string; list: ListState } | null>(null);
  const list = useMemo<ListState>(() => (stored?.request === request ? stored.list : { phase: 'loading' }), [stored, request]);
  const setList = useCallback(
    (next: ListState | ((now: ListState) => ListState)) =>
      setStored((now) => {
        const current: ListState = now?.request === request ? now.list : { phase: 'loading' };
        return { request, list: typeof next === 'function' ? next(current) : next };
      }),
    [request],
  );
  const [video, setVideo] = useState<{ url: string; title: string } | null>(null);
  const generation = useRef(0);
  const autoPages = useRef(0);

  const load = useCallback(
    async (cursor: string | null): Promise<RoomFilePage> => {
      if (listing !== undefined) return listing.call(actions, rid, cursor);
      const rows = await base
        .select({ id: messages.id, ts: messages.ts, authorName: messages.authorName, authorAlias: messages.authorAlias, systemType: messages.systemType, attachments: messages.attachments })
        .from(messages)
        .where(and(eq(messages.rid, rid), isNotNull(messages.attachments)));
      return { files: localRoomFiles(rows), next: null };
    },
    [listing, actions, base, rid],
  );

  useEffect(() => {
    if (!known) return;
    const current = ++generation.current;
    autoPages.current = 0;
    load(null).then(
      (page) => {
        if (current === generation.current) setList({ phase: 'ready', files: appendFiles([], page.files).files, next: page.next, more: false, failed: false });
      },
      (e: unknown) => {
        if (current !== generation.current) return;
        if (listing !== undefined && e instanceof Error && e.message === ROOM_FILES_UNAVAILABLE) setFallback(true);
        else setList({ phase: 'error' });
      },
    );
  }, [known, load, listing, setList]);

  const loadMore = useCallback(() => {
    if (list.phase !== 'ready' || list.more || list.next === null) return;
    const current = generation.current;
    const cursor = list.next;
    setList({ ...list, more: true, failed: false });
    load(cursor).then(
      (page) =>
        current === generation.current &&
        setList((now) => {
          if (now.phase !== 'ready') return now;
          const { files, added } = appendFiles(now.files, page.files);
          // A page of files already listed ends the list, or it would ask forever.
          return { phase: 'ready', files, next: added === 0 && page.files.length > 0 ? null : page.next, more: false, failed: false };
        }),
      () => current === generation.current && setList((now) => (now.phase === 'ready' ? { ...now, more: false, failed: true } : now)),
    );
  }, [list, load, setList]);

  const shown = list.phase === 'ready' ? list.files.filter((f) => (tab === 'media') === isMedia(f)) : [];
  useEffect(() => {
    autoPages.current = 0;
  }, [tab]);
  useEffect(() => {
    if (list.phase !== 'ready' || list.more || list.failed || list.next === null || shown.length >= FILL || autoPages.current >= AUTO_PAGES) return;
    autoPages.current += 1;
    loadMore();
  }, [list, shown.length, loadMore]);

  const openVideo = useCallback(
    (file: RoomFile) => {
      const url = protectedFileUrl(client, file.source.path);
      if (!needsLocalCopy(client, file)) {
        setVideo({ url, title: file.name });
        return;
      }
      decryptedFile({ url, title: file.name, type: file.mime || null, size: file.size, encryption: encryptionOf(file) }).then(
        (local) => setVideo({ url: local, title: file.name }),
        () => notify(t('messageRow.fileOpenFailed')),
      );
    },
    [client, t],
  );

  const { width } = useWindowDimensions();
  const tile = Math.floor((width - GAP * (COLUMNS - 1)) / COLUMNS);
  const footer =
    list.phase !== 'ready' ? null : list.more ? (
      <ActivityIndicator style={styles.spinner} />
    ) : list.next !== null ? (
      <View style={styles.footer}>
        {list.failed && <Text style={[styles.note, { color: c.errorText }]}>{t('roomMedia.loadFailed')}</Text>}
        <Tappable onPress={loadMore} accessibilityRole="button" android_ripple={{ color: c.ripple }} style={[styles.button, { backgroundColor: c.card }]}>
          <Text style={[styles.buttonText, { color: c.text }]}>{t(list.failed ? 'common.retry' : 'roomMedia.loadMore')}</Text>
        </Tappable>
      </View>
    ) : null;
  const empty = <Text style={[styles.note, { color: c.dimmed }]}>{t(tab === 'media' ? 'roomMedia.noMedia' : 'roomMedia.noFiles')}</Text>;

  return (
    <View style={[styles.screen, { backgroundColor: c.background }]}>
      <Stack.Screen options={{ title: t('roomMedia.title') }} />
      <View style={[styles.tabs, { backgroundColor: c.card }]} accessibilityRole="tablist">
        {(['media', 'files'] as const).map((value) => (
          <Tappable
            key={value}
            onPress={() => setTab(value)}
            accessibilityRole="tab"
            accessibilityState={{ selected: tab === value }}
            android_ripple={{ color: c.ripple }}
            style={[styles.tab, tab === value && { backgroundColor: c.accent }]}
          >
            <Text style={[styles.tabText, { color: tab === value ? c.onAccent : c.text }]}>{t(value === 'media' ? 'roomMedia.media' : 'roomMedia.files')}</Text>
          </Tappable>
        ))}
      </View>
      {list.phase === 'loading' ? (
        <ActivityIndicator style={styles.spinner} />
      ) : list.phase === 'error' ? (
        <View style={styles.footer}>
          <Text style={[styles.note, { color: c.errorText }]}>{t('roomMedia.loadFailed')}</Text>
          <Tappable onPress={() => setAttempt((n) => n + 1)} accessibilityRole="button" android_ripple={{ color: c.ripple }} style={[styles.button, { backgroundColor: c.card }]}>
            <Text style={[styles.buttonText, { color: c.text }]}>{t('common.retry')}</Text>
          </Tappable>
        </View>
      ) : tab === 'media' ? (
        <FlatList
          key="media"
          data={shown}
          keyExtractor={(f) => f.id}
          numColumns={COLUMNS}
          columnWrapperStyle={styles.row}
          renderItem={({ item }) => <MediaTile c={c} client={client} file={item} size={tile} onVideo={openVideo} />}
          onEndReached={loadMore}
          onEndReachedThreshold={0.5}
          ListFooterComponent={footer}
          ListEmptyComponent={list.next === null ? empty : null}
          contentContainerStyle={styles.grid}
        />
      ) : (
        <FlatList
          key="files"
          data={shown}
          keyExtractor={(f) => f.id}
          renderItem={({ item }) => <FileRow c={c} client={client} file={item} />}
          onEndReached={loadMore}
          onEndReachedThreshold={0.5}
          ListFooterComponent={footer}
          ListEmptyComponent={list.next === null ? empty : null}
          contentContainerStyle={styles.content}
        />
      )}
      {video !== null && <VideoModal c={c} url={video.url} title={video.title} onClose={() => setVideo(null)} />}
    </View>
  );
}

function encryptionOf(file: RoomFile): FileEncryption | null {
  return attachmentEncryption({ encryption: file.source.encryption });
}

/** The app's own stores (Vibez, WhatsApp) and an encrypted file are read from a local copy, as in the timeline. */
function needsLocalCopy(client: RestClient, file: RoomFile): boolean {
  return client.kind === 'vibez' || client.kind === 'whatsapp' || encryptionOf(file) !== null;
}

/** What tapping a file in the timeline offers: download or share. */
function shareFile(client: RestClient, file: RoomFile, t: TranslateFn): void {
  offerDownloadOrShare(
    {
      key: file.source.path,
      url: protectedFileUrl(client, file.source.path),
      title: file.name,
      type: file.mime || null,
      size: file.size,
      encryption: encryptionOf(file),
      resolve: downloadResolverFor(client.baseUrl),
    },
    t,
  );
}

function useLocalCopy(client: RestClient, file: RoomFile, wanted: boolean): { local: string | null; failed: boolean } {
  const url = protectedFileUrl(client, file.source.path);
  const [copy, setCopy] = useState<{ url: string; local: string | null; failed: boolean } | null>(null);
  const { name, mime, size } = file;
  const encryption = file.source.encryption;
  useEffect(() => {
    if (!wanted) return;
    let alive = true;
    decryptedFile({ url, title: name, type: mime || null, size, encryption: attachmentEncryption({ encryption }) }).then(
      (local) => alive && setCopy({ url, local, failed: false }),
      () => alive && setCopy({ url, local: null, failed: true }),
    );
    return () => {
      alive = false;
    };
  }, [wanted, url, name, mime, size, encryption]);
  return copy?.url === url ? { local: copy.local, failed: copy.failed } : { local: null, failed: false };
}

function MediaTile({ c, client, file, size, onVideo }: { c: Colors; client: RestClient; file: RoomFile; size: number; onVideo: (file: RoomFile) => void }) {
  const t = useT();
  const viewer = useImageViewer();
  const image = file.kind === 'image';
  const local = needsLocalCopy(client, file);
  const copy = useLocalCopy(client, file, image && local && (file.size ?? 0) <= PREVIEW_MAX);
  const remote = useAuthorizedUri(image && !local ? protectedFileUrl(client, file.source.thumbnail ?? file.source.path) : null);
  const picture = local ? copy.local : remote;
  const open = () => {
    if (!image) {
      onVideo(file);
      return;
    }
    if (local && copy.local === null) {
      if (copy.failed || (file.size ?? 0) > PREVIEW_MAX) shareFile(client, file, t);
      return;
    }
    viewer.open({
      uri: copy.local ?? protectedFileUrl(client, file.source.path),
      title: file.name,
      type: file.mime || null,
      key: file.source.path,
      size: file.size,
    });
  };
  return (
    <Tappable
      onPress={open}
      unstable_pressDelay={LIST_PRESS_DELAY}
      accessibilityRole={image ? 'imagebutton' : 'button'}
      accessibilityLabel={image ? file.name : t('videoPlayer.playWithTitle', { title: file.name })}
      style={[styles.tile, { width: size, height: size, backgroundColor: c.card }]}
    >
      {typeof picture === 'string' ? (
        <Image source={{ uri: picture }} style={StyleSheet.absoluteFill} resizeMode="cover" />
      ) : (
        <View style={styles.tileIcon}>
          {image && local && !copy.failed ? <ActivityIndicator color={c.dimmed} /> : <Icon name={image ? 'image-x-generic' : 'video-x-generic'} size={30} color={c.dimmed} />}
        </View>
      )}
      {!image && typeof picture !== 'string' && (
        <Text style={[styles.tileCaption, { color: c.dimmed }]} numberOfLines={1}>
          {file.name}
        </Text>
      )}
      <TransferBar transfer={file.source.path} c={c} radius={0} />
    </Tappable>
  );
}

const FILE_ICONS: Record<RoomFile['kind'], IconName> = {
  image: 'image-x-generic',
  video: 'video-x-generic',
  audio: 'audio-x-generic',
  file: 'text-x-generic',
};

function FileRow({ c, client, file }: { c: Colors; client: RestClient; file: RoomFile }) {
  const t = useT();
  const day = useDayFormatter();
  const audio = file.kind === 'audio';
  const [playing, setPlaying] = useState(false);
  const local = needsLocalCopy(client, file);
  const copy = useLocalCopy(client, file, playing && local);
  const share = () => shareFile(client, file, t);
  const details = [formatSize(file.size, t), file.author || null, file.ts > 0 ? day(file.ts) : null].filter((x): x is string => x !== null).join(' · ');
  const playable = local ? copy.local : protectedFileUrl(client, file.source.path);
  return (
    <View style={styles.rowWrapper}>
      <Tappable
        onPress={audio ? () => setPlaying((p) => !p) : share}
        onLongPress={audio ? share : undefined}
        delayLongPress={350}
        unstable_pressDelay={LIST_PRESS_DELAY}
        android_ripple={{ color: c.ripple }}
        accessibilityRole="button"
        style={styles.fileRow}
      >
        <View style={[styles.fileIcon, { backgroundColor: c.card }]}>
          <Icon name={FILE_ICONS[file.kind]} size={22} color={c.accent} />
        </View>
        <View style={styles.body}>
          <Text style={[styles.name, { color: c.text }]} numberOfLines={2}>
            {file.name}
          </Text>
          {details !== '' && (
            <Text style={[styles.detail, { color: c.dimmed }]} numberOfLines={1}>
              {details}
            </Text>
          )}
        </View>
      </Tappable>
      <TransferBar transfer={file.source.path} c={c} />
      {audio && playing && (
        <View style={styles.player}>
          {copy.failed ? (
            <Text style={[styles.note, { color: c.errorText }]}>{t('messageRow.fileOpenFailed')}</Text>
          ) : playable === null ? (
            <ActivityIndicator color={c.dimmed} />
          ) : (
            <AudioPlayer c={c} url={playable} title={file.name} onLongPress={share} />
          )}
        </View>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  center: { flex: 1, alignItems: 'center', justifyContent: 'center' },
  screen: { flex: 1 },
  tabs: { flexDirection: 'row', margin: 12, padding: 4, borderRadius: 14, gap: 4 },
  tab: { flex: 1, alignItems: 'center', paddingVertical: 8, borderRadius: 10, overflow: 'hidden' },
  tabText: { fontFamily: FONTS.bodyStrong, fontSize: 14 },
  grid: { paddingBottom: 24 },
  row: { gap: GAP, marginBottom: GAP },
  tile: { overflow: 'hidden' },
  tileIcon: { flex: 1, alignItems: 'center', justifyContent: 'center' },
  tileCaption: { position: 'absolute', left: 6, right: 6, bottom: 6, fontFamily: FONTS.body, fontSize: 11, textAlign: 'center' },
  content: { paddingHorizontal: 8, paddingBottom: 24 },
  rowWrapper: { borderRadius: 14, overflow: 'hidden' },
  fileRow: { flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 12, paddingVertical: 10 },
  fileIcon: { width: 44, height: 44, borderRadius: 12, alignItems: 'center', justifyContent: 'center' },
  body: { flex: 1, minWidth: 0, gap: 2 },
  name: { fontFamily: FONTS.bodySemi, fontSize: 15 },
  detail: { fontFamily: FONTS.body, fontSize: 12.5 },
  player: { paddingHorizontal: 12, paddingBottom: 10 },
  spinner: { padding: 24 },
  footer: { alignItems: 'center', gap: 10, padding: 20 },
  note: { textAlign: 'center', padding: 16, fontFamily: FONTS.body, fontSize: 14 },
  button: { borderRadius: 14, paddingVertical: 10, paddingHorizontal: 18, overflow: 'hidden' },
  buttonText: { fontFamily: FONTS.bodyStrong, fontSize: 14 },
});
