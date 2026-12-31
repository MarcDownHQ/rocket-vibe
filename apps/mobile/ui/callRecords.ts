/** Keeps the calls' records in the app's own files, for "Copy call report" (Settings > Voice). */

import Constants from 'expo-constants';
import { Directory, File, Paths } from 'expo-file-system';
import { Platform } from 'react-native';

import { keepCallRecords } from '@rocket-vibe/provider-api/callRecord';

const kept = new Directory(Paths.document, 'calls');

keepCallRecords({
  names: () => (kept.exists ? kept.list().filter((entry) => entry instanceof File).map((file) => file.name) : []),
  read: (name) => new File(kept, name).textSync(),
  append: (name, text) => {
    kept.create({ intermediates: true, idempotent: true });
    new File(kept, name).write(text, { append: true });
  },
  remove: (name) => new File(kept, name).delete(),
  app: `${Constants.expoConfig?.version ?? '?'} ${Platform.OS}`,
});
