import * as Crypto from 'expo-crypto';
import { Platform } from 'react-native';

import { TeamsRings } from '../lib/teamsRings.ts';
import { Background } from '../modules/background/index.ts';
import { VoiceNative } from '../modules/voice/index.ts';
import { translateCurrent } from './i18n.ts';
import { disabledServers } from './disabledServerStore.ts';

export const teamsRings = new TeamsRings({
  id: () => 'teams-' + Crypto.randomUUID(),
  enabled: origin => Background?.accounts().includes(origin) === true && !disabledServers().has(origin),
  show: (ring, remaining) => {
    void VoiceNative?.ringTeams?.(ring.id, ring.callerName || translateCurrent('voice.incoming'), remaining).catch(() => {});
  },
  dismiss: id => { void VoiceNative?.dismissRing(id).catch(() => {}); },
});

if (Platform.OS === 'android' && VoiceNative?.ringTeams) {
  VoiceNative.addListener('declineTeams', ({ id }) => teamsRings.decline(id));
}
