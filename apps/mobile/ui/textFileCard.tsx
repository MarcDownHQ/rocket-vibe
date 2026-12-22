import { Buffer } from 'buffer';
import * as FileSystem from 'expo-file-system/legacy';
import { useEffect, useState } from 'react';
import { Platform, Pressable, StyleSheet, Text, View } from 'react-native';

import type { FileEncryption } from '../lib/e2e/crypto.ts';
import { shownText, textFolds, textPreview, type TextPreview } from '../lib/inlineMedia.ts';
import { decryptedFile } from './attachment.ts';
import { useT } from './i18n.ts';
import { type Colors, FONTS } from './theme.ts';

const MONO_FONT = Platform.select({ android: 'monospace', default: 'Menlo' });

async function readPreview(options: {
  url: string;
  resolve?: (url: string) => Promise<string>;
  title: string | null;
  type: string | null;
  size: number;
  encryption: FileEncryption | null;
}): Promise<TextPreview | null> {
  const url = options.resolve ? await options.resolve(options.url) : options.url;
  const local = await decryptedFile({ url, title: options.title, type: options.type, size: options.size, encryption: options.encryption });
  const base64 = await FileSystem.readAsStringAsync(local, { encoding: FileSystem.EncodingType.Base64 });
  return textPreview(Buffer.from(base64, 'base64'));
}

export function TextFileCard({
  c,
  url,
  resolve,
  title,
  type,
  size,
  encryption = null,
  onLongPress,
  children,
}: {
  c: Colors;
  url: string;
  resolve?: (url: string) => Promise<string>;
  title: string | null;
  type: string | null;
  size: number;
  encryption?: FileEncryption | null;
  onLongPress: (() => void) | undefined;
  children: React.ReactNode;
}) {
  const t = useT();
  const [loaded, setLoaded] = useState<{ url: string; preview: TextPreview | null } | null>(null);
  const [expanded, setExpanded] = useState(false);

  useEffect(() => {
    let active = true;
    readPreview({ url, resolve, title, type, size, encryption }).then(
      (preview) => {
        if (active) setLoaded({ url, preview });
      },
      () => {
        if (active) setLoaded({ url, preview: null });
      },
    );
    return () => {
      active = false;
    };
  }, [url, resolve, title, type, size, encryption]);

  const preview = loaded?.url === url ? loaded.preview : null;
  return (
    <View>
      {children}
      {preview !== null && (
        <Pressable
          onLongPress={onLongPress}
          delayLongPress={350}
          style={[styles.card, { backgroundColor: c.card, borderColor: c.border }]}
        >
          {shownText(preview, expanded).map((line, i) => (
            <Text key={i} style={[styles.line, { color: c.text }]} numberOfLines={1} ellipsizeMode="clip">
              {line === '' ? ' ' : line}
            </Text>
          ))}
          {textFolds(preview) && (
            <Pressable
              onPress={() => setExpanded((open) => !open)}
              hitSlop={8}
              accessibilityRole="button"
              style={styles.toggle}
            >
              <Text style={[styles.toggleText, { color: c.accent }]}>
                {expanded ? t('messageRow.showLess') : t('messageRow.showMore')}
              </Text>
            </Pressable>
          )}
        </Pressable>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  card: {
    marginTop: 6,
    paddingHorizontal: 10,
    paddingVertical: 8,
    borderRadius: 10,
    borderWidth: StyleSheet.hairlineWidth,
    overflow: 'hidden',
  },
  line: { fontFamily: MONO_FONT, fontSize: 12, lineHeight: 17 },
  toggle: { alignSelf: 'flex-start', marginTop: 6 },
  toggleText: { fontFamily: FONTS.bodySemi, fontSize: 13 },
});
