import { useState, useSyncExternalStore, useMemo, useCallback } from 'react';
import { AppState, Text, TextInput, View } from 'react-native';
import { useFocusEffect } from 'expo-router';
import * as Clipboard from 'expo-clipboard';
import {
  configured,
  defaults,
  languageCode,
  providers,
  valid,
  type Preferences,
  type Provider,
} from '../../../packages/message-actions/src/translation.ts';
import { labels } from '../../../packages/message-actions/src/labels.ts';
import { textToCopy } from '../lib/messageActions.ts';
import { useSession } from './session.tsx';
import { useLanguage } from './i18n.ts';
import { useColors } from './theme.ts';
import { Tappable } from './tappable.tsx';
import { useExperimentalProviders } from './experimentalProviders.ts';
import { forSession } from './personalActions.ts';

const noop = () => () => {};
const zero = () => 0;
export function useActions() {
  const { state } = useSession(),
    lang = useLanguage();
  const data = useMemo(() => (state.phase === 'connected' ? forSession(state.session, lang) : null), [state, lang]);
  useSyncExternalStore(data?.subscribe ?? noop, data?.snapshot ?? zero, data?.snapshot ?? zero);
  return data;
}
type Words = { rid: string; id: string; text: string | null; systemType: string | null; form?: string | null };
export function useVisibleTranslations(enabled: boolean) {
  const data = useActions();
  const [visible, setVisible] = useState<Words[]>([]);
  const prefs = data?.prefs;
  useFocusEffect(
    useCallback(() => {
      if (!enabled || !data || !prefs?.rules.length) return;
      const run = () => {
        if (AppState.currentState !== 'active') return;
        for (const row of visible) {
          const text = textToCopy(row.text);
          if (!row.systemType && !row.form && text) void data.run({ room: row.rid, id: row.id, text }, true);
        }
      };
      run();
      const sub = AppState.addEventListener('change', run);
      return () => sub.remove();
    }, [visible, enabled, data, prefs]),
  );
  return setVisible;
}
function Button({ label, run, selected = false }: { label: string; run: () => void; selected?: boolean }) {
  const c = useColors();
  return (
    <Tappable
      onPress={run}
      accessibilityRole="button"
      accessibilityState={{ selected }}
      style={{
        paddingVertical: 9,
        paddingHorizontal: 6,
        borderRadius: 9,
        backgroundColor: selected ? c.surfaceActive : 'transparent',
      }}
    >
      <Text style={{ color: c.accent, fontWeight: '600' }}>{label}</Text>
    </Tappable>
  );
}
function Field({
  label,
  value,
  change,
  secret = false,
}: {
  label: string;
  value: string;
  change: (s: string) => void;
  secret?: boolean;
}) {
  const c = useColors();
  return (
    <View style={{ gap: 4 }}>
      <Text style={{ color: c.dimmed }}>{label}</Text>
      <TextInput
        accessibilityLabel={label}
        autoCorrect={false}
        autoCapitalize="none"
        style={{ backgroundColor: c.card, color: c.text, padding: 12, borderRadius: 10 }}
        value={value}
        onChangeText={change}
        secureTextEntry={secret}
      />
    </View>
  );
}
export function TranslationSettings() {
  const data = useActions(),
    lang = useLanguage(),
    c = useColors(),
    l = labels(lang);
  const unlocked = useExperimentalProviders();
  const [draft, set] = useState(data?.draft ?? data?.prefs ?? defaults(lang));
  const p = !unlocked && draft.provider === 'experimental' ? defaults(lang) : draft;
  const [status, statusText] = useState('');
  if (!data) return null;
  const update = (patch: Partial<Preferences>) => {
    data.draft = { ...p, ...patch };
    set(data.draft);
    statusText('');
  };
  const save = () => {
    if (!valid(p)) {
      statusText(l.error);
      return;
    }
    statusText(data.save(configured(data.prefs, p)) ? l.saved : l.failed);
  };
  return (
    <View style={{ gap: 14 }}>
      <Text style={{ fontWeight: '700', fontSize: 19, color: c.text }}>{l.name}</Text>
      <Text style={{ color: c.dimmed }}>{l.consent}</Text>
      <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
        {(Object.keys(providers) as Provider[])
          .filter((id) => id !== 'experimental' || unlocked)
          .map((provider) => (
            <Button
              key={provider}
              selected={p.provider === provider}
              label={providers[provider] || l.off}
              run={() => {
                if (provider !== p.provider) update({ ...defaults(p.target), provider });
              }}
            />
          ))}
      </View>
      {p.provider !== 'off' && (
        <>
          <Field label={l.target} value={p.target} change={(target) => update({ target })} />
          {p.provider !== 'google' && p.provider !== 'experimental' && (
            <Field label={l.url} value={p.endpoint} change={(endpoint) => update({ endpoint, key: '' })} />
          )}
          {p.provider === 'openai' && (
            <Field label={l.model} value={p.model} change={(model) => update({ model })} />
          )}
          {p.provider === 'experimental' ? (
            <Text style={{ color: c.dimmed }}>{l.experimental}</Text>
          ) : (
            <Field label={l.key} value={p.key} secret change={(key) => update({ key })} />
          )}
        </>
      )}
      <Button label={l.save} run={save} selected />
      <Text accessibilityLiveRegion="polite" style={{ color: c.text }}>
        {status}
      </Text>
      {data.prefs.rules.map((rule) => (
        <Rule key={rule.room} room={rule.room} showRoom />
      ))}
    </View>
  );
}
export function Rule({ room, source, showRoom = false }: { room: string; source?: string; showRoom?: boolean }) {
  const data = useActions(),
    l = labels(useLanguage()),
    c = useColors();
  const [confirm, set] = useState(false),
    [error, fail] = useState(false);
  const current = data?.rule(room);
  if (
    !data ||
    data.prefs.provider === 'experimental' ||
    (!current && (!source || !languageCode(source) || source === data.prefs.target))
  )
    return null;
  const apply = () => {
    fail(!data.save(data.withRule(room, current ? undefined : source), true));
    set(false);
  };
  return (
    <View>
      {confirm && !current ? (
        <>
          <Text style={{ color: c.text }}>{l.notice}</Text>
          <View style={{ flexDirection: 'row' }}>
            <Button label={l.confirm} run={apply} />
            <Button label={l.cancel} run={() => set(false)} />
          </View>
        </>
      ) : (
        <Button
          label={
            (current ? l.stop : l.always) +
            ' · ' +
            (current ?? source) +
            ' → ' +
            data.prefs.target +
            (showRoom ? ' · ' + room : '')
          }
          run={current ? apply : () => set(true)}
        />
      )}
      {error && <Text style={{ color: c.errorText }}>{l.failed}</Text>}
    </View>
  );
}
export function InlineTranslation({ message }: { message: Words }) {
  const data = useActions(),
    l = labels(useLanguage()),
    c = useColors();
  const [target, set] = useState<string | null>(null);
  const m = { room: message.rid, id: message.id, text: textToCopy(message.text) ?? '' };
  const r = data?.result(m);
  if (!data || !r || r.state === 'hidden') return null;
  return (
    <View style={{ marginTop: 8, paddingLeft: 12, borderLeftWidth: 2, borderColor: c.accent }}>
      {r.state === 'ready' ? (
        <>
          <Text style={{ color: c.dimmed }}>
            {r.value.source} → {r.value.target} · {providers[data.prefs.provider]}
          </Text>
          <Text selectable style={{ color: c.text, fontSize: 16 }}>
            {r.value.text}
          </Text>
          {target !== null && (
            <>
              <Field label={l.target} value={target} change={set} />
              <Button
                label={l.translate}
                run={() => {
                  if (languageCode(target)) {
                    void data.run(m, false, target);
                    set(null);
                  }
                }}
              />
            </>
          )}
          <View style={{ flexDirection: 'row', flexWrap: 'wrap' }}>
            <Button label={l.copy} run={() => void Clipboard.setStringAsync(r.value.text)} />
            <Button label={l.change} run={() => set(target === null ? r.value.target : null)} />
            <Button label={l.hide} run={() => data.hide(m)} />
          </View>
          {r.value.target === data.prefs.target && <Rule room={m.room} source={r.value.source} />}
        </>
      ) : (
        <View style={{ flexDirection: 'row', alignItems: 'center', flexWrap: 'wrap' }}>
          <Text style={{ color: c.dimmed }}>{r.state === 'loading' ? l.loading : l.failed}</Text>
          {r.state === 'failed' && <Button label={l.retry} run={() => void data.run(m)} />}
          <Button label={l.hide} run={() => data.hide(m)} />
        </View>
      )}
    </View>
  );
}
