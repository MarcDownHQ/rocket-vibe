import './ui/callRecords.ts';
import './ui/callTimers.ts';
import 'expo-router/entry';
import { AppRegistry, Platform } from 'react-native';

if (Platform.OS === 'android') {
  AppRegistry.registerHeadlessTask('RocketVibeBackground', () => async () => {
    const { receiveInBackground } = await import('./ui/backgroundTask.ts');
    await receiveInBackground();
  });
}
