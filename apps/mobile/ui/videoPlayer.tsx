import { LinearGradient } from 'expo-linear-gradient';
import { useVideoPlayer, VideoView } from 'expo-video';
import { useEffect, useMemo, useState } from 'react';
import { Image, Modal, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { previewsUnasked } from '../lib/inlineMedia.ts';
import { VideoCompressor } from '../modules/video-compressor/index.ts';
import { decryptedFile } from './attachment.ts';
import { useT } from './i18n.ts';
import { type Colors, FONTS } from './theme.ts';
import { Icon } from './icon.tsx';
import { mediaSource } from '../lib/mediaAuth.ts';

export function VideoPlayer({
  c,
  url,
  title,
  onLongPress,
  overlay,
  size,
  resolve,
}: {
  c: Colors;
  url: string;
  title?: string | null;
  onLongPress?: (() => void) | undefined;
  /** Rendered over the card (download progress). */
  overlay?: React.ReactNode;
  size?: number | null | undefined;
  resolve?: (url: string) => Promise<string>;
}) {
  const t = useT();
  const [open, setOpen] = useState<{ source: string; uri: string } | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [poster, setPoster] = useState<{ source: string; local: string; jpeg: string } | null>(null);
  const current = poster?.source === url ? poster : null;
  useEffect(() => {
    if (!VideoCompressor?.preview || (!url.startsWith('file://') && !previewsUnasked('video', size))) return;
    let active = true;
    const load = async () => {
      const source = resolve ? await resolve(url) : url;
      const local = source.startsWith('file://')
        ? source
        : await decryptedFile({ url: source, title, type: 'video/mp4', size: size ?? null });
      if (!active) return;
      const image = await VideoCompressor?.preview?.(local, 'video', 0, 720);
      if (active && image) setPoster({ source: url, local, jpeg: image.jpeg });
    };
    void load().catch(() => {});
    return () => {
      active = false;
    };
  }, [url, resolve, size, title]);
  const play = () => {
    const start = (uri: string) => setOpen({ source: url, uri });
    if (current) return start(current.local);
    if (!resolve) return start(url);
    setFailed(null);
    void resolve(url).then(start, () => setFailed(url));
  };
  if (open?.source === url) return <InlineVideo url={open.uri} c={c} close={() => setOpen(null)} />;

  return (
    <Pressable
      onPress={play}
      onLongPress={onLongPress}
      delayLongPress={350}
      style={[styles.card, { borderColor: c.border }]}
      accessibilityRole="button"
      accessibilityLabel={title ? t('videoPlayer.playWithTitle', { title: title }) : t('videoPlayer.play')}
    >
      {/* Comet aurora, dimmed by a dark scrim: a touch of color
            without the card shouting. */}
      <LinearGradient
        colors={c.brandGradient}
        start={{ x: 0, y: 0 }}
        end={{ x: 1, y: 1 }}
        style={StyleSheet.absoluteFill}
      />
      {current && (
        <Image
          style={StyleSheet.absoluteFill}
          resizeMode="cover"
          source={{ uri: 'data:image/jpeg;base64,' + current.jpeg }}
        />
      )}
      <View style={[StyleSheet.absoluteFill, { backgroundColor: current ? c.lightMediaScrim : c.mediaScrim }]} />

      <LinearGradient colors={c.ctaGradient} start={{ x: 0, y: 0 }} end={{ x: 1, y: 1 }} style={styles.button}>
        {/* A DRAWN triangle, not an emoji ("▶" renders orange on Android). */}
        <View style={[styles.playIcon, { borderLeftColor: c.onAccent }]} />
      </LinearGradient>

      <View style={[styles.footer, { backgroundColor: c.card }]}>
        <Text style={[styles.label, { color: c.text }]} numberOfLines={1}>
          {title ?? t('videoPlayer.video')}
        </Text>
        {failed === url && <Text style={{ color: c.text }}>{t('messageRow.fileOpenFailed')}</Text>}
      </View>
      {overlay}
    </Pressable>
  );
}

function InlineVideo({ url, c, close }: { url: string; c: Colors; close: () => void }) {
  const t = useT();
  const source = useMemo(() => mediaSource(url), [url]);
  const player = useVideoPlayer(source, (p) => p.play());
  return (
    <View
      style={[styles.card, { borderColor: c.border, backgroundColor: c.fullScreenBackground }]}
      onStartShouldSetResponder={() => true}
    >
      <VideoView
        style={StyleSheet.absoluteFill}
        surfaceType="textureView"
        player={player}
        nativeControls
        fullscreenOptions={{ enable: true }}
        contentFit="contain"
      />
      <Pressable
        onPress={close}
        accessibilityRole="button"
        accessibilityLabel={t('common.close')}
        hitSlop={8}
        style={[styles.close, { top: 4, right: 4, backgroundColor: c.card + 'D9' }]}
      >
        <Icon name="window-close" size={16} color={c.text} />
      </Pressable>
    </View>
  );
}

export function VideoModal({
  c,
  url,
  title,
  onClose,
}: {
  c: Colors;
  url: string;
  title: string | null;
  onClose: () => void;
}) {
  const t = useT();
  const insets = useSafeAreaInsets();
  // The player is born here (so on open) and dies on unmount: no native
  // instance for videos nobody watches. Immediate playback, the user tapped
  // "play".
  const source = useMemo(() => mediaSource(url), [url]);
  const player = useVideoPlayer(source, (p) => {
    p.play();
  });

  return (
    <Modal
      visible
      transparent
      animationType="fade"
      statusBarTranslucent
      onRequestClose={onClose}
      supportedOrientations={['portrait', 'landscape']}
    >
      <View style={[styles.background, { backgroundColor: c.fullScreenBackground }]}>
        <VideoView
          player={player}
          style={styles.video}
          contentFit="contain"
          nativeControls
          allowsPictureInPicture={false}
        />
      </View>

      {/* Close cross, its own target above the player. */}
      <Pressable
        onPress={onClose}
        hitSlop={12}
        style={[styles.close, { top: insets.top + 8, backgroundColor: c.card + 'D9' }]}
        accessibilityRole="button"
        accessibilityLabel={t('common.close')}
      >
        <Icon name="window-close" size={18} color={c.text} />
      </Pressable>

      {title != null && title !== '' && (
        <View style={[styles.caption, { bottom: insets.bottom + 12 }]} pointerEvents="none">
          <Text style={[styles.captionText, { color: c.text }]} numberOfLines={2}>
            {title}
          </Text>
        </View>
      )}
    </Modal>
  );
}

const styles = StyleSheet.create({
  card: {
    width: 360,
    maxWidth: '100%',
    aspectRatio: 16 / 9,
    borderRadius: 14,
    borderWidth: 1,
    overflow: 'hidden',
    alignItems: 'center',
    justifyContent: 'center',
  },
  button: {
    width: 52,
    height: 52,
    borderRadius: 26,
    alignItems: 'center',
    justifyContent: 'center',
  },
  playIcon: {
    width: 0,
    height: 0,
    borderTopWidth: 11,
    borderBottomWidth: 11,
    borderLeftWidth: 18,
    borderTopColor: 'transparent',
    borderBottomColor: 'transparent',
    marginLeft: 4, // optical centering of the triangle
  },
  footer: {
    position: 'absolute',
    left: 10,
    maxWidth: '90%',
    bottom: 8,
    paddingHorizontal: 8,
    paddingVertical: 3,
    borderRadius: 8,
  },
  label: { fontFamily: FONTS.bodySemi, fontSize: 12 },
  // The color (`fullScreenBackground`) comes from the theme, set at render.
  background: {
    flex: 1,
    alignItems: 'center',
    justifyContent: 'center',
  },
  video: { width: '100%', height: '100%' },
  close: {
    position: 'absolute',
    right: 12,
    width: 38,
    height: 38,
    borderRadius: 19,
    alignItems: 'center',
    justifyContent: 'center',
  },
  caption: { position: 'absolute', left: 16, right: 16, alignItems: 'center' },
  captionText: { fontFamily: FONTS.body, fontSize: 13, textAlign: 'center' },
});
