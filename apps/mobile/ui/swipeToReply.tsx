import * as Haptics from 'expo-haptics';
import type { ReactNode } from 'react';
import { StyleSheet, View } from 'react-native';
import { Gesture, GestureDetector } from 'react-native-gesture-handler';
import Animated, {
  Extrapolation,
  interpolate,
  runOnJS,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from 'react-native-reanimated';

import { Icon } from './icon.tsx';
import { useColors } from './theme.ts';

/** How far the row must travel to arm the reply. */
export const SWIPE_REPLY_THRESHOLD = 64;
const MAX_TRAVEL = 96;

function buzz(): void {
  void Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light);
}

/**
 * Drag a message to the right to quote it in the composer. The row follows
 * the finger, a reply icon grows at its left and a tick marks the threshold;
 * released past it, `onReply` runs and the row springs back. A vertical move
 * fails the gesture first, so the list keeps scrolling.
 */
export function SwipeToReply({ onReply, children }: { onReply: (() => void) | null; children: ReactNode }) {
  const c = useColors();
  const x = useSharedValue(0);
  const armed = useSharedValue(false);
  const pan = Gesture.Pan()
    .enabled(onReply !== null)
    .activeOffsetX(16)
    .failOffsetX(-12)
    .failOffsetY([-12, 12])
    .onUpdate((e) => {
      const travel = Math.max(0, e.translationX);
      x.value = travel <= SWIPE_REPLY_THRESHOLD ? travel
        : Math.min(MAX_TRAVEL, SWIPE_REPLY_THRESHOLD + (travel - SWIPE_REPLY_THRESHOLD) / 3);
      const past = travel >= SWIPE_REPLY_THRESHOLD;
      if (past !== armed.value) {
        armed.value = past;
        if (past) runOnJS(buzz)();
      }
    })
    .onEnd(() => {
      if (armed.value && onReply !== null) runOnJS(onReply)();
    })
    .onFinalize(() => {
      armed.value = false;
      x.value = withTiming(0, { duration: 180 });
    });
  const row = useAnimatedStyle(() => ({ transform: [{ translateX: x.value }] }));
  const icon = useAnimatedStyle(() => ({
    opacity: interpolate(x.value, [8, SWIPE_REPLY_THRESHOLD], [0, 1], Extrapolation.CLAMP),
    transform: [{ scale: interpolate(x.value, [8, SWIPE_REPLY_THRESHOLD], [0.5, 1], Extrapolation.CLAMP) }],
  }));
  if (onReply === null) return <>{children}</>;
  return (
    <GestureDetector gesture={pan}>
      <View>
        <Animated.View pointerEvents="none" style={[styles.icon, { backgroundColor: c.surfaceActive }, icon]}>
          <Icon name="mail-reply-sender" size={18} color={c.accent} />
        </Animated.View>
        <Animated.View style={row}>{children}</Animated.View>
      </View>
    </GestureDetector>
  );
}

const styles = StyleSheet.create({
  icon: {
    position: 'absolute',
    left: 12,
    top: '50%',
    marginTop: -16,
    width: 32,
    height: 32,
    borderRadius: 16,
    alignItems: 'center',
    justifyContent: 'center',
  },
});
