import { Stack } from 'expo-router';
import { ScrollView } from 'react-native';
import { TranslationSettings } from '../../ui/translations.tsx';
import { useT } from '../../ui/i18n.ts';
import { useColors } from '../../ui/theme.ts';

export default function MessageActionSettings() {
  const t = useT(),
    c = useColors();
  return (
    <ScrollView
      keyboardShouldPersistTaps="handled"
      style={{ backgroundColor: c.background }}
      contentContainerStyle={{ padding: 18, paddingBottom: 64 }}
    >
      <Stack.Screen options={{ title: t('personal.title') }} />
      <TranslationSettings />
    </ScrollView>
  );
}
