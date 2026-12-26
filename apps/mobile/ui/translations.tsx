import { useLayoutEffect, useRef, useState, useSyncExternalStore, useMemo, useCallback } from 'react';
import { AppState, ScrollView, Text, TextInput, View } from 'react-native';
import { useFocusEffect } from 'expo-router';
import * as Clipboard from 'expo-clipboard';
import {
  configured,
  newAction,
  type CustomAction,
  type MessageText,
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
      if (!enabled || !data || (!prefs?.rules.length && !prefs?.actions.some((a) => a.rules.length))) return;
      const run = () => {
        if (AppState.currentState !== 'active') return;
        for (const row of visible) {
          const text = textToCopy(row.text);
          if (!row.systemType && !row.form && text) data.visible({ room: row.rid, id: row.id, text });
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
      <CustomSettings data={data} />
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
  if (!data || (!current && (!source || !languageCode(source) || source === data.prefs.target))) return null;
  const apply = () => {
    fail(!data.save(data.withRule(room, current ? undefined : source), 'rules'));
    set(false);
  };
  return (
    <View>
      {confirm && !current ? (
        <>
          <Text style={{ color: c.text }}>
            {providers[data.prefs.provider]} · {l.notice}
          </Text>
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
  const data = useActions();
  const m = { room: message.rid, id: message.id, text: textToCopy(message.text) ?? '' };
  const r = data?.result(m);
  if (!data) return null;
  const results = data.prefs.actions.map((a) => {
    const value = data.result(m, a.name);
    return value && value.state !== 'hidden' ? (
      <CustomResult data={data} key={JSON.stringify([m.room, m.id, a.name])} a={a} m={m} />
    ) : null;
  });
  if (!r || r.state === 'hidden') return <>{results}</>;
  return (
    <>
      <TranslationResult key={JSON.stringify([m.room, m.id])} message={message} />
      {results}
    </>
  );
}
function TranslationResult({ message }: { message: Words }) {
  const data = useActions(),
    l = labels(useLanguage()),
    c = useColors();
  const [target, set] = useState<string | null>(null);
  const [expanded, expand] = useState(false);
  const m = { room: message.rid, id: message.id, text: textToCopy(message.text) ?? '' };
  const r = data?.result(m);
  if (!data || !r || r.state === 'hidden') return null;
  return (
    <View style={{ marginTop: 8, paddingLeft: 12, borderLeftWidth: 2, borderColor: c.accent }}>
      {r.state === 'ready' ? (
        <>
          <View style={{ flexDirection: 'row', alignItems: 'flex-start', gap: 6 }}>
            <Text selectable style={{ color: c.text, fontSize: 16, flexShrink: 1 }}>{r.value.text}</Text>
            <Tappable accessibilityRole="button" accessibilityLabel={l.name} accessibilityState={{ expanded }}
              hitSlop={8} onPress={() => expand(!expanded)}>
              <Text style={{ color: c.accent, fontSize: 16 }}>…</Text>
            </Tappable>
          </View>
          {expanded && (
            <>
              <Text style={{ color: c.dimmed }}>
                {r.value.source} → {r.value.target} · {providers[data.prefs.provider]}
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
          )}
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

type Account = ReturnType<typeof forSession>;
function CustomSettings({ data }: { data: Account }) {
  const c = useColors(),
    l = labels(useLanguage());
  const [a, set] = useState(data.actionDraft ?? newAction());
  const [status, notify] = useState('');
  function update(patch: Partial<CustomAction>) {
    data.actionDraft = { ...a, ...patch };
    set(data.actionDraft);
    notify('');
  }
  function add() {
    const next = data.adding(a);
    if (!next) {
      notify(l.actionError);
      return;
    }
    if (!data.saveActions(next)) {
      notify(l.actionFailed);
      return;
    }
    data.actionDraft = undefined;
    set(newAction());
    notify(l.saved);
  }
  return (
    <View style={{ gap: 12 }}>
      <Text style={{ fontWeight: '700', fontSize: 19, color: c.text }}>{l.custom}</Text>
      <Text style={{ color: c.dimmed }}>{l.actionConsent}</Text>
      {data.prefs.actions.map((item) => (
        <View key={item.name}>
          <Text style={{ color: c.text }}>
            {item.name} · {item.endpoint}
          </Text>
          {item.rules.map((rule) => (
            <Stop data={data} key={rule.room} a={item} room={rule.room} showRoom />
          ))}
          <Button
            label={l.remove + ' · ' + item.name}
            run={() => notify(data.saveActions(data.removing(item)) ? l.saved : l.actionFailed)}
          />
        </View>
      ))}
      <Field label={l.actionName} value={a.name} change={(name) => update({ name })} />
      <View style={{ flexDirection: 'row', flexWrap: 'wrap' }}>
        {[false, true].map((prompt) => (
          <Button
            key={String(prompt)}
            selected={a.prompt === prompt}
            label={prompt ? l.prompt : l.http}
            run={() => {
              if (prompt !== a.prompt) update({ prompt, endpoint: '', key: '' });
            }}
          />
        ))}
      </View>
      <Field
        label={a.prompt ? l.url : l.address}
        value={a.endpoint}
        change={(endpoint) => update({ endpoint, key: '' })}
      />
      {a.prompt ? (
        <Field label={l.model} value={a.model} change={(model) => update({ model })} />
      ) : (
        <Text style={{ color: c.dimmed }}>{l.httpHint}</Text>
      )}
      <Field label={l.instruction} value={a.instruction} change={(instruction) => update({ instruction })} />
      <Field label={l.key} value={a.key} secret change={(key) => update({ key })} />
      <Button label={l.add} run={add} selected />
      <Text accessibilityLiveRegion="polite" style={{ color: c.text }}>
        {status}
      </Text>
    </View>
  );
}
function Stop({
  data,
  a,
  room,
  showRoom = false,
}: {
  data: Account;
  a: CustomAction;
  room: string;
  showRoom?: boolean;
}) {
  const l = labels(useLanguage()),
    c = useColors();
  const [failed, fail] = useState(false);
  const rule = a.rules.find((r) => r.room === room);
  if (!rule) return null;
  return (
    <>
      <Button
        label={[l.stopAction, a.name, showRoom ? room : '', rule.contains].filter(Boolean).join(' · ')}
        run={() => fail(!data.saveActions(data.trigger(a, room)))}
      />
      {failed && <Text style={{ color: c.errorText }}>{l.actionFailed}</Text>}
    </>
  );
}
export function RoomRules({ room }: { room: string }) {
  const data = useActions();
  return (
    <>
      <Rule room={room} />
      {data?.prefs.actions.map((a) => (
        <Stop data={data} a={a} key={a.name} room={room} />
      ))}
    </>
  );
}
function CustomResult({ data, a, m }: { data: Account; a: CustomAction; m: MessageText }) {
  const l = labels(useLanguage()),
    c = useColors();
  const [confirm, set] = useState(false),
    [filter, change] = useState(''),
    [failed, fail] = useState(false);
  const r = data.result(m, a.name);
  return (
    <View style={{ marginTop: 8, paddingLeft: 12, borderLeftWidth: 2, borderColor: c.accent }}>
      <Text style={{ color: c.dimmed }}>{a.name}</Text>
      {r?.state === 'custom' ? (
        <>
          <Text selectable style={{ color: c.text, fontSize: 16 }}>
            {r.text}
          </Text>
          <Button label={l.copy} run={() => void Clipboard.setStringAsync(r.text)} />
          {a.rules.some((rule) => rule.room === m.room) ? (
            <Stop data={data} a={a} room={m.room} />
          ) : confirm ? (
            <>
              <Text style={{ color: c.text }}>
                {a.endpoint} · {l.actionNotice}
              </Text>
              <Field label={l.filter} value={filter} change={change} />
              <Button
                label={l.confirm}
                run={() => {
                  fail(!data.saveActions(data.trigger(a, m.room, filter)));
                  set(false);
                }}
              />
              <Button label={l.cancel} run={() => set(false)} />
            </>
          ) : (
            <Button label={l.runHere} run={() => set(true)} />
          )}
        </>
      ) : (
        <Text style={{ color: c.dimmed }}>{r?.state === 'loading' ? l.running : l.actionFailed}</Text>
      )}
      {r?.state === 'failed' && <Button label={l.retry} run={() => void data.runAction(m, a)} />}
      {failed && <Text style={{ color: c.errorText }}>{l.actionFailed}</Text>}
      <Button label={l.hide} run={() => data.hide(m, a.name)} />
    </View>
  );
}

export function DraftTranslation({ room, draft, useText }: {
  room: string;
  draft: string;
  useText: (translated: string) => void;
}) {
  const data = useActions();
  const c = useColors();
  const l = labels(useLanguage());
  const prefs = data?.prefs;
  const [target, setTarget] = useState<string>();
  const [preview, show] = useState<Awaited<ReturnType<Account['reviewDraft']>>>();
  const [status, say] = useState('');
  const pending = useRef<AbortController | null>(null);
  const close = useCallback(() => {
    pending.current?.abort();
    pending.current = null;
    setTarget(undefined);
    show(undefined);
    say('');
  }, []);
  useLayoutEffect(() => {
    close();
    return () => pending.current?.abort();
  }, [data, prefs, room, draft, close]);
  if (!data || !prefs || prefs.provider === 'off') return null;
  if (target === undefined) {
    return <Button label={l.draft} run={() => setTarget(data.rule(room) ?? prefs.target)} />;
  }
  const translateDraft = async () => {
    const controller = new AbortController();
    pending.current?.abort();
    pending.current = controller;
    const current = () => pending.current === controller;
    const timeout = setTimeout(() => controller.abort(), 40000);
    say(l.loading);
    show(undefined);
    try {
      const result = await data.reviewDraft(draft, target, controller.signal, current);
      if (current()) {
        show(result);
        say('');
      }
    } catch {
      if (current()) say(l.unverified);
    } finally {
      clearTimeout(timeout);
    }
  };
  return (
    <ScrollView keyboardShouldPersistTaps="handled" style={{ maxHeight: 240, flexGrow: 0 }}
      contentContainerStyle={{ paddingHorizontal: 12, gap: 6 }}>
      <Text style={{ color: c.dimmed }}>{providers[prefs.provider]} · {l.review}</Text>
      <Field label={l.target} value={target} change={(code) => {
        pending.current?.abort();
        pending.current = null;
        show(undefined);
        say('');
        setTarget(code);
      }} />
      <Text selectable style={{ color: c.text }}>{l.original} · {draft}</Text>
      {status !== '' && <Text style={{ color: c.dimmed }}>{status}</Text>}
      {preview && (
        <>
          <Text selectable style={{ color: c.text }}>
            {preview.forward.source} → {preview.forward.target} · {preview.forward.text}
          </Text>
          <Text selectable style={{ color: c.dimmed }}>
            {l.back} · {preview.forward.target} → {preview.forward.source} · {preview.back.text}
          </Text>
        </>
      )}
      <View style={{ flexDirection: 'row', flexWrap: 'wrap' }}>
        <Button label={l.cancel} run={close} />
        {preview ? (
          <Button label={l.use} selected run={() => {
            if (data.prefs === prefs) useText(preview.forward.text);
            close();
          }} />
        ) : status !== l.loading && <Button label={l.translate} selected run={() => void translateDraft()} />}
      </View>
    </ScrollView>
  );
}
