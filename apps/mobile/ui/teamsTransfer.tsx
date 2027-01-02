import { useEffect, useState } from 'react';
import { ActivityIndicator, BackHandler, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';

import { transferTargets, type CallTransfer, type Colleague, type SearchPeople } from '../lib/teamsTransfer.ts';
import { useDebouncedSearch } from './debouncedSearch.ts';
import { useT } from './i18n.ts';
import { type Colors, FONTS } from './theme.ts';

const EMPTY: Colleague[] = [];

function Action({ c, label, press, primary = false }: {
  c: Colors; label: string; press: () => void; primary?: boolean;
}) {
  return (
    <Pressable onPress={press} accessibilityRole="button" android_ripple={{ color: c.ripple }}
      style={[styles.button, { backgroundColor: primary ? c.cyan : c.card }]}>
      <Text style={[styles.buttonText, { color: primary ? '#111326' : c.text }]}>{label}</Text>
    </Pressable>
  );
}

export function TransferResult({ c, message, close }: { c: Colors; message: string; close: () => void }) {
  const t = useT();
  return (
    <View style={styles.center}>
      <Text accessibilityLiveRegion="polite" style={[styles.heading, { color: c.text }]}>{message}</Text>
      <Action c={c} label={t('common.close')} press={close} primary />
    </View>
  );
}

export function TransferPanel({ c, transfer, peer, self, search, resume, connected }: {
  c: Colors; transfer: CallTransfer; peer: string; self: string; search?: SearchPeople; resume: () => void; connected: boolean;
}) {
  const t = useT();
  const { state, name, choose, cancel } = transfer;
  const choosing = state.phase === 'choosing' || state.phase === 'preparing';
  useEffect(() => {
    if (!choosing) return;
    const sub = BackHandler.addEventListener('hardwareBackPress', () => { cancel(); return true; });
    return () => sub.remove();
  }, [choosing, cancel]);

  if (state.phase === 'choosing' && search && connected) {
    return <Chooser c={c} transfer={transfer} peer={peer} self={self} search={search} />;
  }
  const failed = state.phase === 'failed';
  const label = failed ? t('call.transferFailed', { name })
    : state.phase === 'calling' ? t('call.transferCalling', { name })
    : state.phase === 'waiting' ? t('call.transferWaiting', { name })
    : !connected ? t('voice.reconnecting') : !search ? t('search.searchFailed') : t('call.holding');
  return (
    <View style={styles.center}>
      {!failed && (search || !choosing) && <ActivityIndicator size="large" color={c.cyan} />}
      <Text accessibilityLiveRegion="polite" style={[styles.heading, { color: failed ? c.errorText : c.text }]}>{label}</Text>
      {choosing && <Action c={c} label={t('common.cancel')} press={cancel} />}
      {failed && (
        <View style={styles.actions}>
          {connected && search && <Action c={c} label={t('common.retry')} press={choose} primary />}
          <Action c={c} label={t('call.resume')} press={resume} />
        </View>
      )}
    </View>
  );
}

function Chooser({ c, transfer, peer, self, search }: {
  c: Colors; transfer: CallTransfer; peer: string; self: string; search: SearchPeople;
}) {
  const t = useT();
  const [query, setQuery] = useState('');
  const [person, pick] = useState<Colleague | null>(null);
  const { results, answered, message } = useDebouncedSearch(query, EMPTY, search, t('search.searchFailed'));
  const ready = !!query.trim() && answered === query.trim();
  const people = ready && !message ? transferTargets(results, self, transfer.state.peer) : [];
  return (
    <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.panel}>
      {person ? (
        <>
          <Text style={[styles.heading, { color: c.text }]}>{t('call.transferConfirm', { peer, name: person.name })}</Text>
          {person.detail !== person.name && <Text style={[styles.note, { color: c.secondaryText }]}>{person.detail}</Text>}
          <Text style={[styles.note, { color: c.text }]}>{t('call.transferVoicemail')}</Text>
          <Action c={c} label={t('call.transfer')} press={() => transfer.send(person)} primary />
          <Action c={c} label={t('call.transferChange')} press={() => pick(null)} />
          <Action c={c} label={t('common.cancel')} press={transfer.cancel} />
        </>
      ) : (
        <>
          <Text style={[styles.heading, { color: c.text }]}>{t('call.transferTo')}</Text>
          <View style={styles.search}>
            <TextInput value={query} onChangeText={setQuery} autoCapitalize="none" autoCorrect={false}
              accessibilityLabel={t('call.transferSearch')} placeholder={t('call.transferSearch')} placeholderTextColor={c.dimmed}
              style={[styles.field, { backgroundColor: c.card, color: c.text }]} />
            <Action c={c} label={t('common.cancel')} press={transfer.cancel} />
          </View>
          {!ready && !!query.trim() && <ActivityIndicator color={c.cyan} />}
          {ready && !people.length && <Text style={[styles.note, { color: c.secondaryText }]}>{message ?? t('search.noResults')}</Text>}
          {people.map(p => (
            <Pressable key={p.id} accessibilityRole="button" onPress={() => pick(p)}
              android_ripple={{ color: c.ripple }} style={[styles.row, { backgroundColor: c.card }]}>
              <Text style={[styles.buttonText, { color: c.text }]}>{p.name}</Text>
              {p.detail !== p.name && <Text style={[styles.detail, { color: c.secondaryText }]}>{p.detail}</Text>}
            </Pressable>
          ))}
        </>
      )}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  center: { flex: 1, justifyContent: 'center', alignItems: 'center', gap: 18, padding: 22 },
  panel: { padding: 18, gap: 12 },
  heading: { fontFamily: FONTS.title, fontSize: 21, textAlign: 'center' },
  note: { fontFamily: FONTS.body, fontSize: 16, textAlign: 'center' },
  search: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  field: { flex: 1, paddingHorizontal: 14, minHeight: 48, borderRadius: 14, fontFamily: FONTS.body, fontSize: 16 },
  row: { padding: 14, borderRadius: 14, minHeight: 48, gap: 3, justifyContent: 'center' },
  detail: { fontFamily: FONTS.body, fontSize: 14 },
  actions: { flexDirection: 'row', flexWrap: 'wrap', justifyContent: 'center', gap: 10 },
  button: { minHeight: 48, justifyContent: 'center', alignItems: 'center', paddingHorizontal: 16, borderRadius: 24, overflow: 'hidden' },
  buttonText: { fontFamily: FONTS.bodyStrong, fontSize: 16 },
});
