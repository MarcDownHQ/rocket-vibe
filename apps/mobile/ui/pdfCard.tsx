import { useEffect, useState, type ReactNode } from 'react';
import { Image, Pressable, View } from 'react-native';
import type { FileEncryption } from '../lib/e2e/crypto.ts';
import { VideoCompressor } from '../modules/video-compressor/index.ts';
import { decryptedFile } from './attachment.ts';
import { subscribeNativeFile } from '../lib/nativeFiles.ts';
import { useImageViewer } from './imageViewer.tsx';

type Props = {
  url: string;
  size: number;
  resolve?: ((url: string) => Promise<string>) | undefined;
  title: string | null;
  encryption?: FileEncryption | null;
  onLongPress: (() => void) | undefined;
  children: ReactNode;
};

export function PdfCard({ url, size, resolve, title, encryption = null, onLongPress, children }: Props) {
  const viewer = useImageViewer();
  const [first, setFirst] = useState<{ source: string; path: string; pages: number; uri: string } | null>(null);
  useEffect(() => {
    if (!VideoCompressor?.preview) return;
    let active = true;
    const load = async () => {
      const source = resolve ? await resolve(url) : url;
      const path = source.startsWith('file://')
        ? source
        : await decryptedFile({ url: source, size, title, type: 'application/pdf', encryption });
      if (!active) return;
      const result = await VideoCompressor?.preview?.(path, 'pdf', 0, 720);
      if (active && result && result.pages > 0 && result.pages <= 10000) {
        setFirst({ source: url, path, pages: result.pages, uri: 'data:image/jpeg;base64,' + result.jpeg });
      }
    };
    void load().catch(() => {});
    const unsubscribe = subscribeNativeFile(url, () => {
      active = false;
      setFirst(null);
    });
    return () => {
      active = false;
      unsubscribe();
    };
  }, [url, size, resolve, title, encryption]);
  if (!first || first.source !== url) return children;
  const open = () =>
    viewer.openGallery(
      Array.from({ length: first.pages }, (_, page) => {
        let image: Promise<string> | undefined;
        return {
          uri: first.path,
          title,
          local: true,
          resolve: () => {
            image ??= VideoCompressor!.preview!(first.path, 'pdf', page, 1600)
              .then((result) => 'data:image/jpeg;base64,' + result.jpeg)
              .finally(() => {
                image = undefined;
              });
            return image;
          },
        };
      }),
      0,
    );
  return (
    <View>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={title ?? 'PDF'}
        onPress={open}
        onLongPress={onLongPress}
      >
        <Image
          source={{ uri: first.uri }}
          style={{ width: 320, maxWidth: '100%', height: 300, borderRadius: 8 }}
          resizeMode="contain"
        />
      </Pressable>
      {children}
    </View>
  );
}
