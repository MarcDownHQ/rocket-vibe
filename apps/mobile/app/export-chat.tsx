/**
 * "Export chat": the whole conversation in WhatsApp's export format, then the
 * share sheet. WhatsApp's engine writes it itself (`ProviderActions.exportChat`);
 * every other provider pages its server's history here (`historyBefore`) and
 * writes the text, media zipped natively (`modules/archive`). A native
 * `formSheet`: closing it cancels the export and keeps nothing. An export that
 * could not reach the first message says why, and its file is kept only when
 * asked, named as partial.
 */

import { eq } from 'drizzle-orm';
import { Directory, File, Paths } from 'expo-file-system';
import { Stack, useLocalSearchParams, useRouter } from 'expo-router';
import * as Sharing from 'expo-sharing';
import { useEffect, useRef, useState } from 'react';
import { ActivityIndicator, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import type { LocalDatabase } from '../db/client.ts';
import { rooms } from '../db/schema.ts';
import {
  chronological,
  collectHistory,
  exportEntry,
  type ExportEntry,
  exportFileName,
  localDay,
  MediaNames,
  partialPath,
  render,
  stamp,
} from '../lib/chatExport.ts';
import { isDeletedUsername } from '../lib/deletedUser.ts';
import { attachmentEncryption } from '../lib/e2e/crypto.ts';
import type { E2EEngine } from '../lib/e2e/engine.ts';
import type { HistoryMessage, ProviderActions } from '../lib/provider.ts';
import type { RestClient } from '../lib/rest.ts';
import { protectedFileUrl } from '../lib/upload.ts';
import { Archive, type ArchiveEntry } from '../modules/archive/index.ts';
import { decryptedFile } from '../ui/attachment.ts';
import { useDayFormatter, useT } from '../ui/i18n.ts';
import { roomTitle, useDisplayNames, useIdentities } from '../ui/identities.tsx';
import type { TranslateFn, TranslationKey } from '../ui/messages.ts';
import { realNames } from '../ui/realNames.ts';
import { useSession } from '../ui/session.tsx';
import { useSync } from '../ui/sync.tsx';
import { Tappable } from '../ui/tappable.tsx';
import { type Colors, FONTS, useColors } from '../ui/theme.ts';
import { notify } from '../ui/toast.tsx';

type Phase =
  | { kind: 'reading'; messages: number; oldestTs: number; waiting: boolean }
  | { kind: 'writing'; done: number; total: number }
  | { kind: 'sharing' }
  | { kind: 'incomplete'; path: string; messages: number; reason: string; missing: number }
  | { kind: 'failed'; reason: string };

const REASONS: Record<string, TranslationKey> = {
  refused: 'exportChat.reasonRefused',
  unreachable: 'exportChat.reasonUnreachable',
  history_unavailable: 'exportChat.reasonHistory',
  phone_unreachable: 'exportChat.reasonPhone',
  not_connected: 'exportChat.reasonNotConnected',
  write_failed: 'exportChat.reasonWrite',
  export_running: 'exportChat.reasonRunning',
  encrypted: 'exportChat.reasonEncrypted',
};

function reasonText(t: TranslateFn, reason: string, whatsapp: boolean): string {
  if (whatsapp && reason === 'history_unavailable') return t('exportChat.reasonPhoneHistory');
  return t(REASONS[reason] ?? 'exportChat.reasonUnsupported');
}

const fsPath = (uri: string) => decodeURI(uri.replace(/^file:\/\//, ''));
const fileUri = (path: string) => (path.startsWith('file://') ? path : `file://${encodeURI(path)}`);
const FLUSH = 256 * 1024;

function shareFile(path: string, t: TranslateFn): Promise<void> {
  return Sharing.shareAsync(fileUri(path), { mimeType: path.endsWith('.zip') ? 'application/zip' : 'text/plain', dialogTitle: t('exportChat.action') });
}

export default function ExportChatSheet() {
  const { rid, media } = useLocalSearchParams<{ rid: string; media?: string }>();
  const { state } = useSession();
  const sync = useSync();
  const c = useColors();
  if (state.phase !== 'connected' || sync.phase !== 'ready' || typeof rid !== 'string') return null;
  return (
    <Exporter
      key={JSON.stringify(sync.provider.identity) + rid}
      c={c}
      rid={rid}
      media={media === '1'}
      client={state.client}
      base={sync.base}
      actions={sync.actions}
      e2e={sync.e2e}
    />
  );
}

function exportsFolder(): Directory {
  const folder = new Directory(Paths.cache, 'exports');
  if (folder.exists) folder.delete();
  folder.create({ intermediates: true, idempotent: true });
  return folder;
}

function Exporter({ c, rid, media, client, base, actions, e2e }: {
  c: Colors; rid: string; media: boolean; client: RestClient; base: LocalDatabase; actions: ProviderActions; e2e: E2EEngine;
}) {
  const t = useT();
  const day = useDayFormatter();
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const identities = useIdentities();
  const shownNames = useDisplayNames();
  const whatsapp = actions.exportChat !== undefined;
  const [phase, setPhase] = useState<Phase>({ kind: 'reading', messages: 0, oldestTs: 0, waiting: false });
  const stop = useRef<() => void>(() => {});
  const kept = useRef(false);
  const written = useRef<string | null>(null);
  const names = useRef({ identities, shownNames });
  useEffect(() => {
    names.current = { identities, shownNames };
  });

  useEffect(() => {
    let alive = true;
    let cancelled = false;
    const close = () => { if (alive) router.back(); };
    const share = async (path: string, missing: number) => {
      kept.current = true;
      setPhase({ kind: 'sharing' });
      if (missing > 0) notify(t('exportChat.missingMedia', { n: missing }));
      try {
        await shareFile(path, t);
        close();
      } catch {
        if (alive) setPhase({ kind: 'failed', reason: 'share' });
      }
    };
    const finish = (path: string, messages: number, complete: boolean, reason: string | null, missing: number) => {
      if (!alive) return;
      written.current = path === '' ? null : path;
      if (path === '') setPhase({ kind: 'failed', reason: reason ?? 'write_failed' });
      else if (complete) void share(path, missing);
      else setPhase({ kind: 'incomplete', path, messages, reason: reason ?? 'history_unavailable', missing });
    };

    const run = async () => {
      const room = (await base.select().from(rooms).where(eq(rooms.rid, rid)))[0];
      const title = room === undefined ? rid : roomTitle(room, names.current.shownNames);
      const folder = exportsFolder();
      if (actions.exportChat !== undefined) {
        const run = actions.exportChat(rid, fsPath(folder.uri), media, (p) => {
          if (alive) setPhase({ kind: 'reading', messages: p.messages, oldestTs: p.oldestTs, waiting: false });
        });
        stop.current = run.cancel;
        const result = await run.done;
        finish(result.path, result.messages, result.complete, result.reason, result.missingMedia);
        return;
      }
      const historyBefore = actions.historyBefore;
      if (historyBefore === undefined || (client.kind === 'vibez' && room?.encrypted === true)) {
        finish('', 0, false, historyBefore === undefined ? 'unsupported' : 'encrypted', 0);
        return;
      }
      stop.current = () => { cancelled = true; };
      const real = realNames();
      const author = (m: HistoryMessage) => {
        const { identities: ids, shownNames: shown } = names.current;
        const username = ids.get(m.authorId) ?? m.authorName;
        if (client.kind === 'vibez' && isDeletedUsername(username)) return t('common.deletedUser');
        const realName = real && m.authorRealName ? m.authorRealName : null;
        return m.authorAlias ?? shown.get(m.authorId) ?? realName ?? username ?? '?';
      };
      const decrypt = (m: HistoryMessage) => {
        if (m.encryptedRaw === null) return null;
        try {
          return e2e.decryptContent(rid, JSON.parse(m.encryptedRaw));
        } catch {
          return null;
        }
      };
      const entries = new Map<string, ExportEntry>();
      const outcome = await collectHistory((cursor) => historyBefore(rid, room?.type ?? 'c', cursor), {
        onPage: (page) => { for (const m of page) entries.set(m.id, exportEntry(m, { t, author, decrypt })); },
        onProgress: (p) => { if (alive) setPhase({ kind: 'reading', ...p }); },
        cancelled: () => cancelled || !alive,
        sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
      });
      if (!outcome.complete && outcome.reason === 'cancelled') return;
      const { path, messages, missing } = await writeExport(folder, title, chronological(entries.values()), media, client, (done, total) => {
        if (alive) setPhase({ kind: 'writing', done, total });
      }, () => cancelled || !alive);
      finish(path, messages, outcome.complete, outcome.complete ? null : outcome.reason, missing);
    };
    run().catch(() => finish('', 0, false, 'write_failed', 0));

    return () => {
      alive = false;
      stop.current();
      if (!kept.current && written.current !== null) {
        try {
          new File(fileUri(written.current)).delete();
        } catch {
          written.current = null;
        }
      }
    };
  }, [actions, base, client, e2e, media, rid, router, t]);

  const keepPartial = (path: string) => {
    const target = partialPath(path);
    try {
      new File(fileUri(path)).moveSync(new File(fileUri(target)));
    } catch {
      setPhase({ kind: 'failed', reason: 'write_failed' });
      return;
    }
    written.current = target;
    kept.current = true;
    setPhase({ kind: 'sharing' });
    shareFile(target, t).then(() => router.back(), () => setPhase({ kind: 'failed', reason: 'share' }));
  };

  return (
    <View style={[styles.sheet, { paddingBottom: insets.bottom + 16, backgroundColor: c.deepCard }]}>
      <Stack.Screen options={{ headerShown: false }} />
      {phase.kind === 'reading' || phase.kind === 'writing' || phase.kind === 'sharing' ? (
        <>
          <Text style={[styles.title, { color: c.text }]}>{t('exportChat.title')}</Text>
          <View style={styles.progress}>
            <ActivityIndicator color={c.accent} />
            <View style={styles.progressText}>
              {phase.kind === 'reading' && (
                <>
                  <Text style={[styles.line, { color: c.text }]}>{t('exportChat.read', { n: phase.messages })}</Text>
                  {phase.oldestTs > 0 && <Text style={[styles.detail, { color: c.dimmed }]}>{t('exportChat.oldest', { day: day(phase.oldestTs) })}</Text>}
                </>
              )}
              {phase.kind === 'writing' && (
                <>
                  <Text style={[styles.line, { color: c.text }]}>{t('exportChat.writing')}</Text>
                  {phase.total > 0 && <Text style={[styles.detail, { color: c.dimmed }]}>{t('exportChat.media', { done: phase.done, total: phase.total })}</Text>}
                </>
              )}
              {phase.kind === 'sharing' && <Text style={[styles.line, { color: c.text }]}>{t('exportChat.writing')}</Text>}
            </View>
          </View>
          {phase.kind === 'reading' && phase.waiting && <Text style={[styles.detail, { color: c.dimmed }]}>{t('exportChat.waiting')}</Text>}
          {phase.kind === 'reading' && whatsapp && <Text style={[styles.detail, { color: c.dimmed }]}>{t('exportChat.phone')}</Text>}
          {phase.kind !== 'sharing' && <Button c={c} label={t('common.cancel')} onPress={() => router.back()} />}
        </>
      ) : phase.kind === 'incomplete' ? (
        <>
          <Text style={[styles.title, { color: c.text }]}>{t('exportChat.incompleteTitle')}</Text>
          <Text style={[styles.line, { color: c.text }]}>{t('exportChat.incompleteBody', { n: phase.messages })}</Text>
          <Text style={[styles.detail, { color: c.dimmed }]}>{reasonText(t, phase.reason, whatsapp)}</Text>
          {phase.missing > 0 && <Text style={[styles.detail, { color: c.dimmed }]}>{t('exportChat.missingMedia', { n: phase.missing })}</Text>}
          <Button c={c} label={t('exportChat.keepPartial')} strong onPress={() => keepPartial(phase.path)} />
          <Button c={c} label={t('exportChat.discard')} onPress={() => router.back()} />
        </>
      ) : (
        <>
          <Text style={[styles.title, { color: c.text }]}>{t('exportChat.failedTitle')}</Text>
          <Text style={[styles.detail, { color: c.dimmed }]}>{phase.reason === 'share' ? t('exportChat.shareFailed') : reasonText(t, phase.reason, whatsapp)}</Text>
          <Button c={c} label={t('common.close')} onPress={() => router.back()} />
        </>
      )}
    </View>
  );
}

function Button({ c, label, onPress, strong = false }: { c: Colors; label: string; onPress: () => void; strong?: boolean }) {
  return (
    <Tappable
      onPress={onPress}
      accessibilityRole="button"
      android_ripple={{ color: c.ripple }}
      style={[styles.button, { backgroundColor: strong ? c.accent : c.card }]}
    >
      <Text style={[styles.buttonText, { color: strong ? '#FFFFFF' : c.text }]}>{label}</Text>
    </Tappable>
  );
}

/** Writes the text, and with media downloads each file and zips them natively; the media WhatsApp could not have become `<Media omitted>`. */
async function writeExport(
  folder: Directory,
  title: string,
  entries: readonly ExportEntry[],
  media: boolean,
  client: RestClient,
  progress: (done: number, total: number) => void,
  cancelled: () => boolean,
): Promise<{ path: string; messages: number; missing: number }> {
  const zip = media && Archive !== null;
  const text = new File(folder, exportFileName(title, false));
  text.create({ overwrite: true });
  const files = new MediaNames();
  const archived: ArchiveEntry[] = [];
  const total = zip ? entries.reduce((n, e) => n + (e.deleted ? 0 : e.attachments.filter((a) => a.file !== null).length), 0) : 0;
  let done = 0;
  let missing = 0;
  let lines = 0;
  let buffer = '';
  progress(0, total);
  for (const entry of entries) {
    if (cancelled()) throw new Error('cancelled');
    const names: (string | null)[] = [];
    if (zip && !entry.deleted) {
      for (const attachment of entry.attachments) {
        const file = attachment.file;
        if (file === null) {
          names.push(null);
          continue;
        }
        const name = files.next(attachment.kind, attachment.mime, attachment.fileName, localDay(entry.ts));
        try {
          const local = await decryptedFile({
            url: protectedFileUrl(client, file.source.path),
            title: file.name,
            type: file.mime || null,
            size: file.size,
            encryption: attachmentEncryption({ encryption: file.source.encryption }),
          });
          archived.push({ name, path: local, time: entry.ts, compress: false });
          names.push(name);
        } catch {
          files.undo(name);
          missing += 1;
          names.push(null);
        }
        progress(++done, total);
      }
    }
    const line = render(entry, stamp(entry.ts), names);
    if (line === null) continue;
    lines += 1;
    buffer += line;
    if (buffer.length >= FLUSH) {
      text.write(buffer, { append: true });
      buffer = '';
    }
  }
  if (buffer !== '') text.write(buffer, { append: true });
  if (!zip || Archive === null) return { path: fsPath(text.uri), messages: lines, missing };
  const target = new File(folder, exportFileName(title, true));
  await Archive.zip(target.uri, [...archived, { name: exportFileName(title, false), path: text.uri, time: Date.now(), compress: true }]);
  text.delete();
  return { path: fsPath(target.uri), messages: lines, missing };
}

const styles = StyleSheet.create({
  sheet: { paddingTop: 22, paddingHorizontal: 20, gap: 14 },
  title: { fontFamily: FONTS.titleStrong, fontSize: 20 },
  progress: { flexDirection: 'row', alignItems: 'center', gap: 14 },
  progressText: { flex: 1, gap: 2 },
  line: { fontFamily: FONTS.bodyStrong, fontSize: 15 },
  detail: { fontFamily: FONTS.body, fontSize: 14, lineHeight: 20 },
  button: { borderRadius: 14, paddingVertical: 12, paddingHorizontal: 16, alignItems: 'center' },
  buttonText: { fontFamily: FONTS.bodyStrong, fontSize: 15 },
});
