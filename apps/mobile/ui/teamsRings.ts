import * as Crypto from 'expo-crypto';
import * as Notifications from 'expo-notifications';
import { Platform } from 'react-native';

import { TeamsRings } from '../lib/teamsRings.ts';
import { Background } from '../modules/background/index.ts';
import { VoiceNative } from '../modules/voice/index.ts';
import { notify } from './toast.tsx';
import { translateCurrent } from './i18n.ts';
import { disabledServers } from './disabledServerStore.ts';

export function teamsCaller(ring: { callerName: string | null; group?: boolean; declineOnly?: boolean }) {
  const name = ring.callerName || translateCurrent('voice.unknownCaller');
  const label = ring.group ? translateCurrent('voice.groupCall') : translateCurrent('voice.incoming');
  return { name, label: ring.declineOnly ? label + ' · ' + translateCurrent('voice.declineOnly') : label };
}

export const teamsRings = new TeamsRings({
  id: () => 'teams-' + Crypto.randomUUID(),
  enabled: origin => Background?.accounts().includes(origin) === true && !disabledServers().has(origin),
  show: (ring, remaining) => {
    const { name, label } = teamsCaller(ring);
    void VoiceNative?.ringTeams?.(ring.id, name, remaining, !!ring.declineOnly, label, !!ring.replacing).catch(() => {});
  },
  declineFailed: () => notify(translateCurrent('call.declineFailed')),
  missed: ring => {
    void Notifications.scheduleNotificationAsync({
      content: { title: teamsCaller(ring).name, body: translateCurrent('call.missed') },
      trigger: null,
    }).catch(() => {});
  },
  dismiss: id => { void VoiceNative?.dismissRing(id).catch(() => {}); },
});

export function answerWaiting(id: string): void {
  void teamsRings.answerWaiting(id).catch(() => notify(translateCurrent('call.joinFailed')));
}

if (Platform.OS === 'android' && VoiceNative?.ringTeams) {
  VoiceNative.addListener('answerWaiting', ({ id }) => answerWaiting(id));
  VoiceNative.addListener('declineTeams', ({ id }) => teamsRings.decline(id));
}
