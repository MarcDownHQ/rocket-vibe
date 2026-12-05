import type { useRouter } from 'expo-router';
import { Alert } from 'react-native';

import { Archive } from '../modules/archive/index.ts';
import type { ProviderActions } from '../lib/provider.ts';
import { dismissible } from './alerts.ts';
import type { TranslateFn } from './messages.ts';

/** Whether this account can export a room at all: the engine writes it, or the server's history is paged here. */
export function canExport(actions: ProviderActions): boolean {
  return actions.exportChat !== undefined || actions.historyBefore !== undefined;
}

/** Asks with or without media, then leaves the sheet it is asked from for the export sheet; media need the engine or the native archive. */
export function offerExport(router: ReturnType<typeof useRouter>, t: TranslateFn, actions: ProviderActions, rid: string): void {
  const open = (media: boolean) => {
    router.back();
    router.push({ pathname: '/export-chat', params: { rid, media: media ? '1' : '0' } });
  };
  const media = actions.exportChat !== undefined || Archive !== null;
  Alert.alert(
    t('exportChat.action'),
    t('exportChat.askBody'),
    [
      { text: t('common.cancel'), style: 'cancel' },
      { text: t('exportChat.withoutMedia'), onPress: () => open(false) },
      ...(media ? [{ text: t('exportChat.withMedia'), onPress: () => open(true) }] : []),
    ],
    dismissible(),
  );
}
