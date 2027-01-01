import { experimentalEnabled } from './experimentalProviders.ts';
import { createHash } from 'crypto';
import { fetch as expoFetch } from 'expo/fetch';
import * as SecureStore from 'expo-secure-store';
import {
  defaults,
  PersonalActions,
  valid,
  type Preferences,
  type CustomAction,
} from '../../../packages/message-actions/src/translation.ts';
import type { Session } from '../lib/auth.ts';

const ids = new WeakMap<Session, string>();
function key(session: Session) {
  const existing = ids.get(session);
  if (existing) return existing;
  const id =
    'actions.' +
    createHash('sha256')
      .update(
        JSON.stringify([
          session.kind,
          session.baseUrl,
          session.userId,
          session.nativeInstanceId,
          session.nativeDataEpoch,
        ]),
      )
      .digest('hex');
  ids.set(session, id);
  return id;
}
class AccountActions extends PersonalActions {
  storageKey: string;
  draft?: Preferences;
  actionDraft?: CustomAction;
  constructor(storageKey: string, language: string) {
    let prefs = defaults(language);
    try {
      const data = SecureStore.getItem(storageKey);
      if (data) {
        const saved = JSON.parse(data);
        if (valid(saved) && Array.isArray(saved.rules)) prefs = saved;
      }
    } catch {
      prefs = defaults(language);
    }
    super(
      prefs,
      async (url, { responseType, ...init }) => {
        const response = await expoFetch(url, { ...init, method: 'POST', credentials: 'omit', redirect: 'error' });
        if (!response.ok) throw Error('Translation failed');
        return responseType === 'text' ? response.text() : response.json();
      },
      experimentalEnabled,
      'batch',
    );
    this.storageKey = storageKey;
  }
  saveActions(actions: CustomAction[]) {
    return this.save({ ...this.prefs, actions }, 'actions');
  }
  save(p: Preferences, change: 'translation' | 'rules' | 'actions' = 'translation') {
    try {
      SecureStore.setItem(this.storageKey, JSON.stringify(p), {
        keychainAccessible: SecureStore.WHEN_UNLOCKED_THIS_DEVICE_ONLY,
      });
    } catch {
      return false;
    }
    if (change === 'actions') this.setActions(p.actions);
    else if (change === 'rules') this.setRules(p.rules);
    else {
      this.draft = undefined;
      this.configure(p);
    }
    return true;
  }
}
const loaded = new Map<string, AccountActions>();
export function forSession(session: Session, language: string) {
  const id = key(session);
  let current = loaded.get(id);
  if (!current) {
    current = new AccountActions(id, language);
    loaded.set(id, current);
  }
  return current;
}
export async function forgetActions(session: Session) {
  const id = key(session);
  loaded.get(id)?.configure(defaults('en'));
  loaded.delete(id);
  await SecureStore.deleteItemAsync(id).catch(() => {});
}
