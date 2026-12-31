/**
 * JavaScript's timers stop behind another app or a locked phone, unless a
 * headless task runs: one does for as long as a call holds the account's socket.
 */
import { AppRegistry, Platform } from 'react-native';

import { callLink } from '../lib/callLink.ts';
import { VoiceNative } from '../modules/voice/index.ts';

if (Platform.OS === 'android') {
  AppRegistry.registerHeadlessTask('RocketVibeCall', () => () => callLink.idle());
  let awake = false;
  callLink.onChange(() => {
    if (callLink.awake === awake) return;
    awake = callLink.awake;
    if (awake) void VoiceNative?.keepTimers?.().catch(() => {});
  });
}
