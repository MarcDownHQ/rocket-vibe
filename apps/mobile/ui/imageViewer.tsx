/**
 * Full-screen image viewer ("lightbox") with zoom.
 *
 * A tap on an image attachment opens the full-resolution ORIGINAL (see
 * `messageRow.tsx`: `title_link` is shown, not Rocket.Chat's 480 px
 * thumbnail). Interactions: pinch to zoom, pan once zoomed, double-tap to
 * zoom in/out, swipe down to close, swipe sideways between a message's
 * images.
 *
 * Key constraint: the protected URL carries `rc_uid`/`rc_token` in its query.
 * It must NEVER go through an expo-router route param: that would be a secret
 * in a serialisable URL. So it is kept in memory, in a context's state, and
 * shown through a react-native native `Modal`: the Modal renders in a window
 * above the whole navigation stack.
 *
 * A `Modal` is a SEPARATE native window: the root `GestureHandlerRootView`
 * does not cover it. It needs a DEDICATED one inside, otherwise no gesture is
 * caught there.
 */

import { type ComponentProps, createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';
import {
  ActivityIndicator,
  Image,
  Modal,
  Pressable,
  StyleSheet,
  Text,
  useWindowDimensions,
  View,
} from 'react-native';
import { Gesture, GestureDetector, GestureHandlerRootView } from 'react-native-gesture-handler';
import Animated, {
  runOnJS,
  type SharedValue,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { saveInBackground } from './attachmentActions.ts';
import { useT } from './i18n.ts';
import { FONTS, useColors } from './theme.ts';
import { Icon } from './icon.tsx';
import { progressLabel, useProgress } from './transfers.ts';
import {useNativePreview} from './nativePreview.ts';
import { useAuthorizedUri } from './authorizedImage.ts';
import { imageOffset } from './imageZoom.ts';

export type ImageTarget = {
  /** Absolute, already authenticated URL (rc_uid/rc_token included). */
  uri: string;
  width?: number | null;
  height?: number | null;
  title?: string | null;
  /** The image's MIME, when the message carries it: names the saved file. */
  type?: string | null;
  /** Server path, without token: the transfer key, shared with the message row. */
  key?: string | null;
  /** File size announced by the message, in bytes. */
  size?: number | null;
  /** Device file (attachment not sent yet): nothing to download. */
  local?: boolean;
  resolve?: () => Promise<string>;
};

type ViewerContext = {
  /** Opens the image full screen. */
  open: (target: ImageTarget) => void;
  openGallery: (targets: ImageTarget[], index: number) => void;
};

type Shown = { targets: ImageTarget[]; index: number };

const Context = createContext<ViewerContext | null>(null);

const ZOOM_MAX = 5;
const ZOOM_DOUBLE_TAP = 2.5;
/** Swiping past this threshold (unzoomed) closes the viewer. */
const CLOSE_THRESHOLD = 120;
const PAGE_THRESHOLD = 0.2;
const PAGE_VELOCITY = 600;
const AXIS_SLOP = 10;

export function ImageViewerProvider({ children }: { children: React.ReactNode }) {
  const [shown, setShown] = useState<Shown | null>(null);
  const open = useCallback((target: ImageTarget) => setShown({ targets: [target], index: 0 }), []);
  const openGallery = useCallback((targets: ImageTarget[], index: number) => {
    if (targets.length > 0) setShown({ targets, index: Math.min(Math.max(index, 0), targets.length - 1) });
  }, []);
  const close = useCallback(() => setShown(null), []);
  const goTo = useCallback((index: number) => setShown((s) => (s === null || s.index === index ? s : { ...s, index })), []);
  const value = useMemo(() => ({ open, openGallery }), [open, openGallery]);

  return (
    <Context.Provider value={value}>
      {children}
      <ImageModal shown={shown} onClose={close} onIndex={goTo} />
    </Context.Provider>
  );
}

export function useImageViewer(): ViewerContext {
  const context = useContext(Context);
  if (context === null) {
    throw new Error('useImageViewer called outside <ImageViewerProvider>.');
  }
  return context;
}

function tighten(value: number, min: number, max: number): number {
  'worklet';
  return Math.min(Math.max(value, min), max);
}

function useTargetUri(target: ImageTarget | null): string | null {
  const [resolved, setResolved] = useState<{ target: ImageTarget; uri: string } | null>(null);
  useEffect(() => {
    if (!target?.resolve) return;
    let active = true;
    target.resolve().then(
      (uri) => {
        if (active) setResolved({ target, uri });
      },
      () => {},
    );
    return () => {
      active = false;
    };
  }, [target]);
  if (target === null) return null;
  if (!target.resolve) return target.uri;
  return resolved?.target === target ? resolved.uri : null;
}

function ViewerPage({
  target,
  left,
  width,
  zoom,
  activeAspect,
}: {
  target: ImageTarget;
  left: number;
  width: number;
  zoom: ComponentProps<typeof Animated.View>['style'];
  activeAspect: SharedValue<number> | null;
}) {
  const t = useT();
  const c = useColors();
  const imageUri = useAuthorizedUri(useNativePreview(useTargetUri(target)));
  const [loaded, setLoaded] = useState<string | null>(null);
  const [aspect, setAspect] = useState(target.width && target.height ? target.width / target.height : 0);
  useEffect(() => {
    activeAspect?.set(aspect);
  }, [activeAspect, aspect]);
  return (
    <View style={[styles.page, { left, width }]}>
      {(!imageUri || loaded !== imageUri) && (
        <ActivityIndicator color={c.accent} size="large" style={StyleSheet.absoluteFill} />
      )}
      <Animated.View style={[styles.frame, zoom]}>
        <Image
          source={imageUri ? { uri: imageUri } : undefined}
          style={styles.image}
          resizeMode="contain"
          // Full-resolution decode then GPU scaling: zoom reveals real detail. Safe:
          // at most three images are mounted.
          resizeMethod="scale"
          onLoad={({ nativeEvent: { source } }) => {
            if (source.width > 0 && source.height > 0) setAspect(source.width / source.height);
          }}
          onLoadEnd={() => setLoaded(imageUri ?? null)}
          accessibilityLabel={target.title ?? t('viewer.image')}
        />
      </Animated.View>
    </View>
  );
}

function ImageModal({
  shown,
  onClose,
  onIndex,
}: {
  shown: Shown | null;
  onClose: () => void;
  onIndex: (index: number) => void;
}) {
  const target = shown === null ? null : (shown.targets[shown.index] ?? null);
  const count = shown?.targets.length ?? 0;
  const index = shown?.index ?? 0;
  const currentUri = useTargetUri(target);
  const imageUri = useAuthorizedUri(useNativePreview(currentUri));
  const t = useT();
  const c = useColors();
  const insets = useSafeAreaInsets();
  const { width: pageWidth, height: pageHeight } = useWindowDimensions();
  const transferKey = target === null ? null : (target.key ?? target.uri);
  const progress = useProgress(transferKey);

  const save = () => {
    if (target === null || transferKey === null || currentUri === null) return;
    saveInBackground(
      {
        key: transferKey,
        url: currentUri,
        title: target.title ?? null,
        // A viewer only shows images: without a MIME, the file still goes to the gallery.
        type: target.type ?? 'image/jpeg',
        size: target.size ?? null,
      },
      t,
    );
  };

  const scale = useSharedValue(1);
  const x = useSharedValue(0);
  const y = useSharedValue(0);
  const anchor = useSharedValue({ x: 0, y: 0, scale: 1 });
  const aspect = useSharedValue(0);
  const height = useSharedValue(pageHeight);
  const strip = useSharedValue(0);
  const axis = useSharedValue<'idle' | 'page' | 'dismiss' | 'pinch'>('idle');
  const at = useSharedValue(0);
  const pages = useSharedValue(0);
  const width = useSharedValue(pageWidth);

  // The Modal is reused from one image to the next: reset the zoom on each
  // open or page, otherwise the next one would show already zoomed/offset.
  useEffect(() => {
    if (target !== null) {
      scale.set(1);
      x.set(0);
      y.set(0);
    }
  }, [target, pageWidth, pageHeight, scale, x, y]);

  useEffect(() => {
    at.set(index);
    pages.value = count;
    width.value = pageWidth;
    strip.set(-index * pageWidth);
  }, [index, count, pageWidth, at, pages, width, strip]);

  const flatten = useCallback(() => {
    'worklet';
    scale.set(withTiming(1));
    x.set(withTiming(0));
    y.set(withTiming(0));
  }, [scale, x, y]);

  const pinch = Gesture.Pinch()
    .onStart((e) => {
      axis.value = 'pinch';
      strip.set(-at.value * width.value);
      anchor.value = {
        scale: scale.value,
        x: (e.focalX - width.value / 2 - x.value) / scale.value,
        y: (e.focalY - height.value / 2 - y.value) / scale.value,
      };
    })
    .onUpdate((e) => {
      scale.set(tighten(anchor.value.scale * e.scale, 0.9, ZOOM_MAX));
      const offset = imageOffset(
        width.value, height.value, aspect.value, scale.value,
        e.focalX - width.value / 2 - anchor.value.x * scale.value,
        e.focalY - height.value / 2 - anchor.value.y * scale.value,
      );
      x.set(offset.x);
      y.set(offset.y);
    })
    .onEnd(() => {
      if (scale.value <= 1) flatten();
    });

  const move = Gesture.Pan()
    .maxPointers(1)
    .onBegin(() => {
      axis.value = 'idle';
    })
    .onChange((e) => {
      if (axis.value === 'pinch' || e.numberOfPointers > 1) return;
      if (scale.value > 1) {
        const offset = imageOffset(
          width.value, height.value, aspect.value, scale.value, x.value + e.changeX, y.value + e.changeY,
        );
        x.set(offset.x);
        y.set(offset.y);
        return;
      }
      if (axis.value === 'idle' && Math.max(Math.abs(e.translationX), Math.abs(e.translationY)) > AXIS_SLOP) {
        axis.value = Math.abs(e.translationX) > Math.abs(e.translationY) ? 'page' : 'dismiss';
      }
      if (axis.value === 'page') {
        const edge = (at.value === 0 && e.translationX > 0) || (at.value === pages.value - 1 && e.translationX < 0);
        strip.set(-at.value * width.value + (edge ? e.translationX / 3 : e.translationX));
      } else if (axis.value === 'dismiss') {
        y.set(e.translationY);
      }
    })
    .onEnd((e, success) => {
      // Unzoomed: a firm swipe down closes, a firm swipe sideways turns the
      // page; otherwise snap back. Zoomed: the offset is kept.
      if (axis.value === 'pinch' || scale.value > 1) return;
      if (!success) {
        strip.set(withTiming(-at.value * width.value));
        flatten();
        return;
      }
      if (axis.value === 'page') {
        let next = at.value;
        const far = width.value * PAGE_THRESHOLD;
        if ((e.translationX < -far || e.velocityX < -PAGE_VELOCITY) && next < pages.value - 1) next += 1;
        else if ((e.translationX > far || e.velocityX > PAGE_VELOCITY) && next > 0) next -= 1;
        at.set(next);
        strip.set(withTiming(-next * width.value, { duration: 200 }, () => {
          runOnJS(onIndex)(next);
        }));
        return;
      }
      if (e.translationY > CLOSE_THRESHOLD) {
        runOnJS(onClose)();
      } else {
        x.set(withTiming(0));
        y.set(withTiming(0));
      }
    });

  const doubleTap = Gesture.Tap()
    .numberOfTaps(2)
    .onEnd((e) => {
      if (scale.value > 1) {
        flatten();
      } else {
        const offset = imageOffset(
          width.value, height.value, aspect.value, ZOOM_DOUBLE_TAP,
          (e.x - width.value / 2) * (1 - ZOOM_DOUBLE_TAP),
          (e.y - height.value / 2) * (1 - ZOOM_DOUBLE_TAP),
        );
        x.set(withTiming(offset.x));
        y.set(withTiming(offset.y));
        scale.set(withTiming(ZOOM_DOUBLE_TAP));
      }
    });

  const simpleTap = Gesture.Tap()
    .numberOfTaps(1)
    .onEnd(() => {
      // Zoomed, a single tap zooms out; otherwise it closes.
      if (scale.value > 1) flatten();
      else runOnJS(onClose)();
    });

  const gestures = Gesture.Race(
    Gesture.Simultaneous(pinch, move),
    Gesture.Exclusive(doubleTap, simpleTap),
  );

  const styleImage = useAnimatedStyle(() => ({
    transform: [{ translateX: x.value }, { translateY: y.value }, { scale: scale.value }],
  }));
  const styleStrip = useAnimatedStyle(() => ({
    transform: [{ translateX: strip.value }],
  }));

  const mounted = shown === null ? [] : shown.targets.flatMap((page, i) => (Math.abs(i - index) <= 1 ? [{ page, i }] : []));

  return (
    <Modal
      visible={target !== null}
      transparent
      animationType="fade"
      statusBarTranslucent
      onRequestClose={onClose}
    >
      {/* The Modal is a separate native window: its own gesture root. */}
      <GestureHandlerRootView style={styles.root}>
        <View style={[styles.background, { backgroundColor: c.fullScreenBackground }]}>
          {target !== null && (
            <GestureDetector gesture={gestures}>
              <View style={styles.frame} onLayout={(e) => height.set(e.nativeEvent.layout.height)}>
                <Animated.View style={[styles.strip, { width: pageWidth * count }, styleStrip]}>
                  {mounted.map(({ page, i }) => (
                    <ViewerPage
                      key={`${i}:${page.key ?? page.uri}`}
                      target={page}
                      left={i * pageWidth}
                      width={pageWidth}
                      zoom={i === index ? styleImage : null}
                      activeAspect={i === index ? aspect : null}
                    />
                  ))}
                </Animated.View>
              </View>
            </GestureDetector>
          )}
        </View>

        {/* Close cross, above the gestures, with its own target. */}
        <Pressable
          onPress={onClose}
          hitSlop={12}
          style={[styles.close, { top: insets.top + 8, backgroundColor: c.card + 'D9' }]}
          accessibilityRole="button"
          accessibilityLabel={t('common.close')}
        >
          <Icon name="window-close" size={18} color={c.text} />
        </Pressable>

        {target?.local !== true && (
          <Pressable
            onPress={save}
            disabled={progress !== undefined || currentUri === null || !!currentUri.startsWith('rv-preview:')&&!imageUri}
            hitSlop={12}
            style={[styles.save, { top: insets.top + 8, backgroundColor: c.card + 'D9' }]}
            accessibilityRole="button"
            accessibilityLabel={t('messageActions.save')}
          >
            {progress === undefined ? (
              <Icon name="folder-download" size={18} color={c.text} />
            ) : (
              <Text style={[styles.percentage, { color: c.text }]}>
                {progressLabel(progress)}
              </Text>
            )}
          </Pressable>
        )}

        {count > 1 && (
          <View style={[styles.position, { top: insets.top + 8, backgroundColor: c.card + 'D9' }]} pointerEvents="none">
            <Text style={[styles.positionText, { color: c.text }]}>{`${index + 1} / ${count}`}</Text>
          </View>
        )}

        {target?.title != null && target.title !== '' && (
          <View style={[styles.caption, { bottom: insets.bottom + 12 }]} pointerEvents="none">
            <Text style={[styles.captionText, { color: c.text }]} numberOfLines={2}>
              {target.title}
            </Text>
          </View>
        )}
      </GestureHandlerRootView>
    </Modal>
  );
}

const styles = StyleSheet.create({
  root: { flex: 1 },
  // The colour (`fullScreenBackground`) comes from the theme, set at render.
  background: {
    flex: 1,
    alignItems: 'center',
    justifyContent: 'center',
  },
  frame: { width: '100%', height: '100%' },
  strip: { position: 'absolute', top: 0, bottom: 0, left: 0 },
  page: { position: 'absolute', top: 0, bottom: 0, alignItems: 'center', justifyContent: 'center' },
  position: {
    position: 'absolute',
    left: 12,
    height: 38,
    paddingHorizontal: 14,
    borderRadius: 19,
    alignItems: 'center',
    justifyContent: 'center',
  },
  positionText: { fontFamily: FONTS.bodySemi, fontSize: 14 },
  image: { width: '100%', height: '100%' },
  close: {
    position: 'absolute',
    right: 12,
    width: 38,
    height: 38,
    borderRadius: 19,
    alignItems: 'center',
    justifyContent: 'center',
  },
  save: {
    position: 'absolute',
    right: 62,
    width: 38,
    height: 38,
    borderRadius: 19,
    alignItems: 'center',
    justifyContent: 'center',
  },
  percentage: { fontFamily: FONTS.bodySemi, fontSize: 11 },
  caption: {
    position: 'absolute',
    left: 16,
    right: 16,
    alignItems: 'center',
  },
  captionText: { fontFamily: FONTS.body, fontSize: 13, textAlign: 'center' },
});
