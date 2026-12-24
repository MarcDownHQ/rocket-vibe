import { Redirect, Stack, useLocalSearchParams } from 'expo-router';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AppState, ActivityIndicator, KeyboardAvoidingView, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';

import type { LiveNotes, NoteCursor } from '@rocket-vibe/provider-api/provider';
import { mergeNotes, notePosition } from '../lib/noteMerge.ts';
import { messageTree } from '../lib/markdown.ts';
import { NOTES_CONFLICT, type ProviderActions, type RoomNotes } from '../lib/provider.ts';
import { FormatRow } from '../ui/formatRow.tsx';
import { useT, useTimeFormatter } from '../ui/i18n.ts';
import { MessageBody, RenderGuard } from '../ui/markdown.tsx';
import { useSession } from '../ui/session.tsx';
import { useSync } from '../ui/sync.tsx';
import { Tappable } from '../ui/tappable.tsx';
import { type Colors, FONTS, useColors } from '../ui/theme.ts';

/**
 * A room's notes: the markdown rendered like a message, an edit mode on the
 * raw text with a formatting row, saved whole against the revision the edit
 * started from. A save someone made in between keeps the draft and says so;
 * saving again goes over it. Going back keeps an unsaved edit for when the
 * screen reopens, as long as the app runs.
 */

const REFRESH_MS = 10_000;

const leftDrafts = new Map<string, { text: string; revision: string }>();

export default function NotesScreen() {
  const { rid } = useLocalSearchParams<{ rid: string }>();
  const { state } = useSession();
  const sync = useSync();
  const c = useColors();
  const t = useT();

  if (state.phase === 'disconnected') return <Redirect href="/login" />;
  if (state.phase !== 'connected' || sync.phase !== 'ready' || typeof rid !== 'string') {
    return (
      <View style={[styles.center, { backgroundColor: c.background }]}>
        <Stack.Screen options={{ title: t('notes.title') }} />
        <ActivityIndicator />
      </View>
    );
  }
  return <Notes key={sync.generation + rid} c={c} actions={sync.actions} rid={rid} />;
}

type Phase = { phase: 'loading' } | { phase: 'ready'; notes: RoomNotes } | { phase: 'error' };

function Notes({ c, actions, rid }: { c: Colors; actions: ProviderActions; rid: string }) {
  const t = useT();
  const formatTime = useTimeFormatter();
  const [state, setState] = useState<Phase>({ phase: 'loading' });
  const account = useSession().state;
  const draftKey = (account.phase === 'connected' ? account.session.baseUrl + '\n' + account.session.userId + '\n' : '') + rid;
  const [kept] = useState(() => leftDrafts.get(draftKey) ?? null);
  const [draft, setDraft] = useState<string | null>(kept?.text ?? null);
  // What a save replaces: the revision the edit started from.
  const base = useRef(kept?.revision ?? '');
  const selected = useRef({ start: 0, end: 0 });
  const [placed, setPlaced] = useState<{ start: number; end: number } | undefined>(undefined);
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const editing = draft !== null;
  const [peers, setPeers] = useState<NoteCursor[]>([]);
  const [dirty, setDirty] = useState(false);
  const text = useRef(draft);
  const current = useRef<RoomNotes | null>(null);
  const live = useRef<LiveNotes | undefined>(undefined);
  const busy = useRef(false);
  const mounted = useRef(false);
  const conflict = useRef(false);

  const update = useCallback((value: string | null, modified: boolean) => {
    text.current = value;
    setDraft(value);
    setDirty(modified);
    if (value === null) {
      leftDrafts.delete(draftKey);
      live.current?.cursor(null);
    } else {
      leftDrafts.set(draftKey, { text: value, revision: base.current });
    }
  }, [draftKey]);

  const receive = useCallback((notes: RoomNotes, sent?: string) => {
    const old = current.current;
    const local = text.current;
    if (local !== null && (sent !== undefined || base.current !== notes.revision)) {
      const ancestor = sent ?? (old?.revision === base.current && actions.liveNotes ? old.markdown : null);
      const merged = ancestor === null || conflict.current ? null : mergeNotes(ancestor, local, notes.markdown);
      base.current = notes.revision;
      if (merged === null) {
        conflict.current = true;
        setNotice(t('notes.conflict'));
        update(local, true);
      } else {
        update(merged, merged !== notes.markdown);
      }
    }
    current.current = notes;
    setState({ phase: 'ready', notes });
  }, [actions, t, update]);

  useEffect(() => {
    let alive = true, pending = false;
    mounted.current = true;
    const read = async () => {
      if (!alive || !actions.roomNotes || (current.current && text.current !== null && !actions.liveNotes)) return;
      if (busy.current) { pending = true; return; }
      busy.current = true;
      pending = false;
      try {
        const notes = await actions.roomNotes(rid);
        if (alive) receive(notes);
      } catch {
        if (alive && !current.current) setState({ phase: 'error' });
      } finally {
        busy.current = false;
        if (alive && pending) void read();
      }
    };
    void read();
    let refresh: ReturnType<typeof setTimeout> | undefined;
    live.current = actions.liveNotes?.(rid, () => {
      clearTimeout(refresh);
      refresh = setTimeout(() => void read(), 300);
    }, setPeers);
    const timer = setInterval(() => { if (AppState.currentState === 'active') void read(); }, REFRESH_MS);
    return () => {
      alive = false;
      mounted.current = false;
      clearTimeout(refresh);
      clearInterval(timer);
      live.current?.close();
      live.current = undefined;
    };
  }, [actions, rid, receive]);

  const save = useCallback(async (automatic = false) => {
    const sent = text.current;
    if (busy.current || !current.current || sent === null || !actions.saveRoomNotes) return;
    if (sent === current.current.markdown) {
      if (!automatic) update(null, false);
      else setDirty(false);
      return;
    }
    busy.current = true;
    setSaving(true);
    try {
      const notes = await actions.saveRoomNotes(rid, sent, base.current);
      if (!mounted.current) return;
      conflict.current = false;
      setNotice(null);
      receive(notes, sent);
      if (!automatic && text.current === notes.markdown) update(null, false);
    } catch (e) {
      if (!mounted.current) return;
      if ((e as { code?: string }).code === NOTES_CONFLICT) {
        const newer = await actions.roomNotes?.(rid).catch(() => null);
        if (!mounted.current) return;
        if (newer && newer.revision !== base.current) receive(newer);
        else setNotice(t('notes.conflict'));
      } else {
        setNotice(t((e as { code?: string }).code === 'notes_structure' ? 'notes.structure' : 'notes.saveFailed'));
      }
    } finally {
      busy.current = false;
      if (mounted.current) setSaving(false);
    }
  }, [actions, rid, receive, update, t]);

  useEffect(() => {
    if (!actions.liveNotes || !dirty || saving || notice || draft === null) return;
    const timer = setInterval(() => void save(true), 1000);
    return () => clearInterval(timer);
  }, [actions, dirty, saving, notice, draft, save]);

  const notes = state.phase === 'ready' ? state.notes : null;
  const tree = useMemo(() => (notes && notes.markdown.trim() !== '' ? messageTree(null, notes.markdown) : null), [notes]);
  const edited = notes?.updatedBy && notes.updatedAt !== null
    ? t('notes.edited', { name: notes.updatedBy, time: formatTime(notes.updatedAt) })
    : null;

  const header = () => {
    if (editing) {
      return (
        <View style={styles.actions}>
          <HeaderButton c={c} label={t('notes.cancel')} disabled={saving} onPress={() => { conflict.current = false; update(null, false); setNotice(null); }} />
          <HeaderButton c={c} label={t('notes.save')} onPress={() => void save()} disabled={saving} strong />
        </View>
      );
    }
    if (notes?.editable) {
      return <HeaderButton c={c} label={t('notes.edit')} onPress={() => { base.current = notes.revision; conflict.current = false; update(notes.markdown, false); setNotice(null); }} />;
    }
    return null;
  };

  return (
    <KeyboardAvoidingView style={[styles.screen, { backgroundColor: c.background }]} behavior="padding">
      <Stack.Screen options={{ title: t('notes.title'), headerRight: header }} />
      {peers.length > 0 && <Text style={[styles.notice, { color: c.accent }]}>
        {peers.map(p => p.name + ' ' + notePosition(draft ?? notes?.markdown ?? '', p.offset)).join(' · ')}
      </Text>}
      {notice !== null && <Text style={[styles.notice, { color: c.accent }]}>{notice}</Text>}
      {state.phase === 'loading' && <View style={styles.center}><ActivityIndicator /></View>}
      {state.phase === 'error' && <Text style={[styles.empty, { color: c.secondaryText }]}>{t('notes.loadFailed')}</Text>}
      {state.phase === 'ready' && editing && (
        <FormatRow
          marks="notes"
          c={c}
          apply={(edit) => {
            if (draft === null) return;
            const { start, end } = selected.current;
            const edited = edit(draft, Math.min(start, end), Math.max(start, end));
            update(edited.text, true);
            selected.current = { start: edited.start, end: edited.end };
            // A frame later: the field applies a selection against its new text.
            requestAnimationFrame(() => setPlaced({ start: edited.start, end: edited.end }));
          }}
        />
      )}
      {state.phase === 'ready' && editing && (
        <TextInput
          style={[styles.editor, { color: c.text, borderColor: c.border }]}
          value={draft}
          onChangeText={value => update(value, true)}
          selection={placed}
          onSelectionChange={(event) => {
            selected.current = event.nativeEvent.selection;
            live.current?.cursor(Array.from((text.current ?? '').slice(0, selected.current.start)).length);
            setPlaced(undefined);
          }}
          multiline
          autoFocus
          textAlignVertical="top"
          accessibilityLabel={t('notes.title')}
        />
      )}
      {state.phase === 'ready' && !editing && (
        <ScrollView contentContainerStyle={styles.content}>
          {tree === null
            ? <Text style={[styles.empty, { color: c.secondaryText }]}>{t('notes.empty')}</Text>
            : <RenderGuard key={notes?.revision} fallback={<Text style={{ color: c.text }}>{notes?.markdown}</Text>}><MessageBody tree={tree} c={c} /></RenderGuard>}
          {edited !== null && <Text style={[styles.edited, { color: c.secondaryText }]}>{edited}</Text>}
        </ScrollView>
      )}
    </KeyboardAvoidingView>
  );
}

function HeaderButton({ c, label, onPress, disabled = false, strong = false }: { c: Colors; label: string; onPress: () => void; disabled?: boolean; strong?: boolean }) {
  return (
    <Tappable onPress={onPress} disabled={disabled} hitSlop={8} accessibilityRole="button" accessibilityLabel={label}>
      <Text style={[styles.headerButton, { color: c.accent, fontFamily: strong ? FONTS.bodySemi : FONTS.body, opacity: disabled ? 0.5 : 1 }]}>{label}</Text>
    </Tappable>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1 },
  center: { flex: 1, alignItems: 'center', justifyContent: 'center' },
  content: { padding: 16, gap: 12 },
  empty: { padding: 16, fontFamily: FONTS.body, fontSize: 15 },
  edited: { fontFamily: FONTS.body, fontSize: 12 },
  notice: { paddingHorizontal: 16, paddingTop: 10, fontFamily: FONTS.body, fontSize: 13 },
  editor: { flex: 1, margin: 12, padding: 12, borderWidth: StyleSheet.hairlineWidth, borderRadius: 8, fontFamily: 'monospace', fontSize: 14 },
  actions: { flexDirection: 'row', gap: 16 },
  headerButton: { fontSize: 15, paddingHorizontal: 4 },
});
