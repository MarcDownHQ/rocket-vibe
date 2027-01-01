import { type ReactNode, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { Gesture, GestureDetector, GestureHandlerRootView } from 'react-native-gesture-handler';
import Animated, { runOnJS, useAnimatedStyle, useSharedValue } from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { useT } from './i18n.ts';
import { zoomScreen } from './imageZoom.ts';

const fit = { scale: 1, x: 0, y: 0 };

export function ShareZoom({ aspect, close, children }: { aspect: number; close: () => void; children: ReactNode }) {
  const t = useT();
  const insets = useSafeAreaInsets();
  const [{ width, height }, setSize] = useState({ width: 0, height: 0 });
  const zoom = useSharedValue(fit);
  const anchor = useSharedValue({ start: fit, x: 0, y: 0 });
  const pinch = Gesture.Pinch()
    .onStart(e => {
      anchor.set({ start: zoom.value, x: e.focalX - width / 2, y: e.focalY - height / 2 });
    })
    .onUpdate(e => {
      const { start, x, y } = anchor.value;
      zoom.set(zoomScreen(width, height, aspect, start, e.scale, x, y, e.focalX - width / 2 - x, e.focalY - height / 2 - y));
    });
  const pan = Gesture.Pan().maxPointers(1).onChange(e => {
    if (e.numberOfPointers === 1 && zoom.value.scale > 1) {
      zoom.set(zoomScreen(width, height, aspect, zoom.value, 1, 0, 0, e.changeX, e.changeY));
    }
  });
  const twice = Gesture.Tap().numberOfTaps(2).onEnd((e, success) => {
    if (success) zoom.set(zoom.value.scale > 1 ? fit : zoomScreen(width, height, aspect, fit, 3, e.x - width / 2, e.y - height / 2));
  });
  const tap = Gesture.Tap().onEnd((_, success) => {
    if (success) runOnJS(close)();
  });
  const gestures = Gesture.Race(Gesture.Simultaneous(pinch, pan), Gesture.Exclusive(twice, tap));
  const transform = useAnimatedStyle(() => {
    const { scale, x, y } = zoomScreen(width, height, aspect, zoom.value, 1);
    return { transform: [{ translateX: x }, { translateY: y }, { scale }] };
  });
  const button = (label: string, text: string, press: () => void) => (
    <Pressable accessibilityRole="button" accessibilityLabel={label} onPress={press} style={styles.button}>
      <Text style={styles.icon}>{text}</Text>
    </Pressable>
  );
  return (
    <GestureHandlerRootView style={styles.screen}>
      <GestureDetector gesture={gestures}>
        <View style={styles.screen} onLayout={({ nativeEvent: { layout } }) => {
          setSize({ width: layout.width, height: layout.height });
          zoom.set(fit);
        }}>
          <Animated.View style={[StyleSheet.absoluteFill, transform]}>{children}</Animated.View>
        </View>
      </GestureDetector>
      <View style={[styles.tools, { marginBottom: insets.bottom + 4, marginTop: 4 }]}>
        {button(t('voice.zoomOut'), '−', () => zoom.set(zoomScreen(width, height, aspect, zoom.get(), 0.8)))}
        {button(t('voice.fitScreen'), '⛶', () => zoom.set(fit))}
        {button(t('voice.zoomIn'), '+', () => zoom.set(zoomScreen(width, height, aspect, zoom.get(), 1.25)))}
        {button(t('voice.exitFullscreen'), '×', close)}
      </View>
    </GestureHandlerRootView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: '#000000', overflow: 'hidden' },
  tools: { alignSelf: 'center', flexDirection: 'row', backgroundColor: 'rgba(25,23,36,0.9)', borderRadius: 28 },
  button: { width: 48, height: 48, justifyContent: 'center', alignItems: 'center' },
  icon: { color: '#ffffff', fontSize: 24 },
});
