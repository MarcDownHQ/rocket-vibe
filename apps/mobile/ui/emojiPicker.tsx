/**
 * The emoji picker: a panel that takes the keyboard's place, with a search,
 * category tabs and a grid to pick from.
 *
 * Everything is NATIVE: a `FlatList` grid, `Text`/`Image`, no UI kit or
 * WebView (ROADMAP §4.2). Data comes from `lib/emojis.ts` (`emojisByCategory`,
 * 1918 base codes, classified) and the server customs; glyph/image resolution
 * and insertion reuse `resolve` (`ui/emojiCompletion.tsx`), sole judge of
 * standard vs custom.
 *
 * Insertion happens AT THE CURSOR with no space (`insertAtCursor` in the
 * composer): emojis go side by side, like the system keyboard. The panel stays
 * open after a pick, so several can be chained.
 *
 * The search, tabs and grid are `EmojiGrid`, free of any keyboard machinery:
 * the message sheet (`app/message-actions.tsx`) shows it on its own to react
 * with any emoji.
 */

import { type RefObject, useCallback, useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import {
  FlatList,
  ScrollView,
  Alert,
  InteractionManager,
  Keyboard,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  useWindowDimensions,
  View,
} from 'react-native';
import { useKeyboardState, useReanimatedKeyboardAnimation } from 'react-native-keyboard-controller';
import Animated, {
  runOnJS,
  useAnimatedReaction,
  useAnimatedStyle,
  useDerivedValue,
  withTiming,
} from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { type SuggestionEmoji } from '../lib/emojiCompletion.ts';
import { findEmoji, toned } from './emojiChoices.ts';
import { rememberEmoji, setTone, useEmojiHistory } from './emojiHistory.ts';
import { dismissible } from './alerts.ts';
import { useSession } from './session.tsx';
import { unicodeOfShortcode, emojisByCategory, type EmojiCategory } from '../lib/emojis.ts';
import { customEmojiCodes, onCustomEmojisChange } from '../lib/customEmojis.ts';
import { ImageEmoji } from './emojiImage.tsx';
import { resolve, type RenderedSuggestion } from './emojiCompletion.tsx';
import { useT } from './i18n.ts';
import type { TranslationKey } from './messages.ts';
import { useHardwareBack } from './hardwareBack.ts';
import { type Colors, LIST_PRESS_DELAY, FONTS } from './theme.ts';
import { Tappable } from './tappable.tsx';
import { Icon, type IconName } from './icon.tsx';

/** Target cell width; the column count follows from the screen. */
const TARGET_CELL = 46;

/**
 * Fallback when no keyboard has been measured yet (panel opened without ever
 * typing): ~42% of the screen, bounded. Once a keyboard has shown, ITS height
 * is used: the panel takes exactly its place, with no gap.
 */
function defaultHeight(screenHeight: number): number {
  return Math.min(360, Math.max(260, Math.round(screenHeight * 0.42)));
}

/** Clean panel slide, matched to an Android keyboard's duration. */
const SWIPE_DURATION = 250;

/**
 * `yielded`: the keyboard is coming up to take the place back. The panel KEEPS
 * its target; its displayed height melts at the keyboard's pace (same
 * SharedValue), so the composer does not move a pixel. It only goes back to
 * `closed` once the keyboard is up, when the height is already 0 and nothing shows.
 */
type PanelState = 'closed' | 'open' | 'yielded';

/**
 * Drives a composer's emoji panel: the emoji / keyboard toggle, back that closes it
 * instead of leaving the screen, and the height matched to the real keyboard.
 * Shared by room and thread: same gestures, one mechanism.
 */
export function useEmojiPanel(fieldRef: RefObject<TextInput | null>) {
  const [state, setState] = useState<PanelState>('closed');
  const { height: screenHeight } = useWindowDimensions();
  const insets = useSafeAreaInsets();
  const keyboardHeight = useKeyboardState((s) => s.height);
  const keyboardVisible = useKeyboardState((s) => s.isVisible);
  const { height: keyboardLive } = useReanimatedKeyboardAnimation();

  // The keyboard height drops to 0 when it closes: keep the last useful
  // measurement, that is what the panel must fill.
  const [lastHeight, setLastHeight] = useState(0);
  if (keyboardHeight > 0 && keyboardHeight !== lastHeight) setLastHeight(keyboardHeight);

  // Measured from the bottom of the window, the keyboard height includes the
  // navigation bar, which `KeyboardAvoidingContainer` already pays as margin: subtract it.
  const height = lastHeight > 0 ? Math.max(180, lastHeight - insets.bottom) : defaultHeight(screenHeight);

  // The panel mounts once the screen has settled, at zero height, and never
  // unmounts. Mounting the grid costs several frames: on the emoji button tap that cost
  // would land right on the critical path and look like a freeze. Paid while the
  // screen is idle, it does not show; the tap then only changes a height.
  // `runAfterInteractions` waits for the room opening (and its scroll) to finish,
  // so as not to make it stutter instead.
  const [mounted, setMounted] = useState(false);
  useEffect(() => {
    const task = InteractionManager.runAfterInteractions(() => setMounted(true));
    return () => task.cancel();
  }, []);

  // End of `yielded`: when the keyboard has FINISHED covering the panel, not
  // before. `useKeyboardState` raises `isVisible` on `keyboardWillShow`, so at
  // the START of the rise: relying on it reset the target to 0 while the
  // keyboard was still rising, the panel folded on its own timing on top, and
  // the composer dipped before rising again. We read the SharedValue, fed frame
  // by frame: the moment the keyboard covers everything, the displayed height is
  // already 0 and the switch to `closed` does not show.
  const closeIfYielded = useCallback(() => setState((e) => (e === 'yielded' ? 'closed' : e)), []);
  useAnimatedReaction(
    () => -keyboardLive.value >= height + insets.bottom,
    (covered, before) => {
      if (covered && before === false) runOnJS(closeIfYielded)();
    },
  );

  const toggle = useCallback(() => {
    // The next state is computed HERE, and side effects run AFTER `setState`: an
    // updater must stay PURE (StrictMode doubles it, an interrupted concurrent
    // render replays it), and a `Keyboard.dismiss()` run once too often during
    // the animation can make `useAnimatedReaction` miss its transition, leaving
    // the panel `yielded`, with space reserved under the composer.
    const next: PanelState = state !== 'open' ? 'open' : keyboardVisible ? 'closed' : 'yielded';
    setState(next);
    if (next !== 'open') fieldRef.current?.focus();
    else Keyboard.dismiss();
  }, [state, fieldRef, keyboardVisible]);

  // Touching the field gives the place back to the keyboard.
  const onFocus = useCallback(
    () => setState((e) => (e === 'open' ? (keyboardVisible ? 'closed' : 'yielded') : e)),
    [keyboardVisible],
  );
  const close = useCallback(() => setState('closed'), []);

  useHardwareBack(state === 'open', close);

  return {
    /** True when the panel holds the place (the button shows the keyboard, banners hidden). */
    open: state === 'open',
    /** Mounted (possibly at zero height). */
    mounted,
    /** CONTENT size: stable, so the grid is not re-measured on open. */
    height,
    /** Target height; 0 folds. */
    target: state === 'closed' ? 0 : height,
    /**
     * Should the panel animate ITSELF? Keyboard open, no: it is already retracting
     * and uncovering the panel at its own pace; animating as well would race the
     * two and the composer would dip. Keyboard closed (BY FAR the most common
     * case, emojis opened without typing): nothing drives it, and without this the
     * panel pops up in one block.
     */
    swiped: !keyboardVisible,
    toggle,
    onFocus,
    close,
  };
}

/** No server emoji: a stable empty list, for the memo below. */
const NO_CUSTOMS: readonly string[] = [];

/** Active tab: a standard category, or the server customs. */
type Tab = EmojiCategory | 'custom' | 'recent';

const TABS: { key: Tab; icon: IconName; labelKey: TranslationKey }[] = [
  { key: 'recent', icon: 'emoji-recent', labelKey: 'emojiPicker.recent' },
  { key: 'custom', icon: 'network-server', labelKey: 'emojiPicker.custom' },
  { key: 'people', icon: 'emoji-people', labelKey: 'emojiPicker.people' },
  { key: 'nature', icon: 'emoji-nature', labelKey: 'emojiPicker.nature' },
  { key: 'food', icon: 'emoji-food', labelKey: 'emojiPicker.food' },
  { key: 'activity', icon: 'emoji-activities', labelKey: 'emojiPicker.activity' },
  { key: 'travel', icon: 'emoji-travel', labelKey: 'emojiPicker.travel' },
  { key: 'objects', icon: 'emoji-objects', labelKey: 'emojiPicker.objects' },
  { key: 'symbols', icon: 'emoji-symbols', labelKey: 'emojiPicker.symbols' },
  { key: 'flags', icon: 'emoji-flags', labelKey: 'emojiPicker.flags' },
];

export function EmojiPicker({
  c,
  height,
  target,
  swiped,
  onPick,
}: {
  c: Colors;
  /** Content size, stable: the grid is measured once, not on every open. */
  height: number;
  /** Target height (`useEmojiPanel`), 0 to fold. */
  target: number;
  /** The panel animates itself (no keyboard does it for it). */
  swiped: boolean;
  /** Receives what is inserted: a glyph (standard) or `:name:` (custom). */
  onPick: (insertion: string) => void;
}) {
  const insets = useSafeAreaInsets();
  const { height: keyboard } = useReanimatedKeyboardAnimation();

  // Opening with the keyboard open: instant, its retraction uncovers the panel
  // (formula below). Otherwise the panel slides on its own.
  const [searching, setSearching] = useState(false);
  const searchHeight = Math.min(height, 168);
  const showResultsAboveKeyboard = searching && !swiped;
  const liveTarget = useDerivedValue(() =>
    target > 0 && !swiped ? target : withTiming(target, { duration: SWIPE_DURATION }),
  );
  // The panel fills ONLY what the keyboard frees: `KeyboardAvoidingContainer`
  // already pays `max(inset, keyboardHeight)` as bottom margin, and both read
  // the same SharedValue, fed frame by frame on the native side. Constant sum,
  // so the composer stays still, opening and closing alike: no jump, no JS
  // animation to sync with the system's.
  const style = useAnimatedStyle(() => ({
    height:
      showResultsAboveKeyboard && target > 0
        ? searchHeight
        : Math.max(0, liveTarget.value - Math.max(0, -keyboard.value - insets.bottom)),
  }));

  return (
    <Animated.View
      importantForAccessibility={target === 0 ? 'no-hide-descendants' : 'auto'}
      style={[styles.panel, { backgroundColor: c.card, borderTopColor: c.border }, style]}
    >
      {/* FIXED-size content behind the wrapper, which is what animates: the grid
          is measured once and for all, never frame by frame. */}
      <EmojiGrid
        c={c}
        height={showResultsAboveKeyboard ? searchHeight : height}
        visible={target > 0}
        onSearchFocus={setSearching}
        onPick={(pick) => onPick(pick.insertion)}
      />
    </Animated.View>
  );
}

/**
 * Search, category tabs (plus the server's emoji) and the grid, at a fixed
 * `height`. `customs: false` leaves the server's emoji out of the tabs AND of
 * the search: a private Vibez conversation only takes standard emoji.
 * `width` is the grid's own width when it is narrower than the window.
 * `standard` keeps only the standard emoji it accepts (Rocket.Chat reactions:
 * the glyphs its `chat.react` has a code for); the composer passes none.
 */
export function EmojiGrid({
  c,
  height,
  width: ownWidth,
  visible = true,
  onSearchFocus,
  customs: withCustoms = true,
  standard,
  onPick,
}: {
  c: Colors;
  height: number;
  width?: number;
  visible?: boolean;
  onSearchFocus?: (focused: boolean) => void;
  customs?: boolean;
  standard?: (code: string) => boolean;
  /** The picked emoji: its code and type, its glyph or image, its insertion. */
  onPick: (pick: RenderedSuggestion) => void;
}) {
  const t = useT();
  const window = useWindowDimensions();
  const width = ownWidth ?? window.width;
  const columns = Math.max(6, Math.floor(width / TARGET_CELL));
  const { state } = useSession();
  const session = state.phase === 'connected' ? state.session : undefined;
  const history = useEmojiHistory(session);
  const { tone } = history;
  const [recent, setRecent] = useState(history.recent);
  if (!visible && recent !== history.recent) setRecent(history.recent);
  const [tab, setTab] = useState<Tab>('recent');
  const [tones, setTones] = useState(false);
  const [search, setSearch] = useState('');

  // SUBSCRIBED, not frozen at mount: this panel NEVER unmounts (`useEmojiPanel`
  // mounts it once and for all), and `syncCustomEmojis` runs AFTER `ready`: on
  // first install the list read at mount is empty, the custom tab would not exist and
  // search would offer no custom for the whole session. The frozen cache of
  // `customEmojiCodes` is the stable snapshot `useSyncExternalStore` requires.
  const allCustoms = useSyncExternalStore(onCustomEmojisChange, customEmojiCodes);
  const customs = withCustoms ? allCustoms : NO_CUSTOMS;
  const customSet = useMemo(() => new Set(customs), [customs]);
  const byCategory = useMemo(() => emojisByCategory(), []);

  const query = search.trim();
  if (!visible && search) setSearch('');
  if (!visible && tones) setTones(false);
  const tabs = TABS.filter((item) => item.key !== 'custom' || customs.length > 0);
  const active = tab === 'custom' && !customs.length ? 'recent' : tab;
  const cellSize = Math.floor((width - 4) / columns);
  type Row = { title: TranslationKey } | { cells: SuggestionEmoji[] };
  const rows = useMemo(() => {
    const result: Row[] = [];
    function add(title: TranslationKey, items: SuggestionEmoji[], limit?: number) {
      const shown = items
        .filter((item) =>
          item.type === 'custom'
            ? customSet.has(item.code)
            : (!standard || standard(item.code)) && unicodeOfShortcode(item.code) !== null,
        )
        .slice(0, limit);
      if (!shown.length) return;
      result.push({ title });
      for (let i = 0; i < shown.length; i += columns) result.push({ cells: shown.slice(i, i + columns) });
    }
    const custom = (limit?: number) => customs.slice(0, limit).map((code) => ({ code, type: 'custom' as const }));
    const group = (name: EmojiCategory) =>
      byCategory[name].map((code) => ({
        code: toned(code, tone, standard),
        type: 'standard' as const,
      }));
    if (query) add('emojiPicker.results', findEmoji(query, customs, tone, standard));
    else if (active === 'recent') {
      add('emojiPicker.recent', recent, columns);
      add('emojiPicker.custom', custom(columns));
      add('emojiPicker.people', group('people'));
    } else if (active === 'custom') add('emojiPicker.custom', custom());
    else add(TABS.find((item) => item.key === active)!.labelKey, group(active));
    return result;
  }, [active, columns, query, recent, standard, customs, customSet, tone, byCategory]);
  const tints = ['👋', '👋🏻', '👋🏼', '👋🏽', '👋🏾', '👋🏿'];

  function cell(item: SuggestionEmoji) {
    const resolved = resolve(item);
    const { glyph, uri } = resolved;
    return (
      <Tappable
        key={item.type + item.code}
        onPress={() => {
          if (session) rememberEmoji(session, item);
          onPick(resolved);
        }}
        onLongPress={() =>
          Alert.alert(
            glyph ?? t('emojiPicker.custom'),
            ':' + item.code + ':',
            [{ text: t('common.close'), style: 'cancel' }],
            dismissible(),
          )
        }
        android_ripple={{ color: c.ripple, borderless: true, radius: cellSize / 2 - 2 }}
        unstable_pressDelay={LIST_PRESS_DELAY}
        style={[styles.case, { width: cellSize, height: cellSize }]}
        accessibilityRole="button"
        accessibilityLabel={':' + item.code + ':'}
      >
        {uri !== null ? (
          <ImageEmoji uri={uri} style={styles.customImage} code={item.code} />
        ) : (
          <Text style={styles.glyph}>{glyph}</Text>
        )}
      </Tappable>
    );
  }
  return (
    <View style={{ height }}>
      <View style={[styles.search, { backgroundColor: c.deepCard }]}>
        <Icon name="system-search" size={16} color={c.tertiaryText} />
        <TextInput
          value={search}
          onChangeText={setSearch}
          onFocus={() => {
            setTones(false);
            onSearchFocus?.(true);
          }}
          onBlur={() => onSearchFocus?.(false)}
          placeholder={t('emojiPicker.search')}
          placeholderTextColor={c.tertiaryText}
          autoCapitalize="none"
          autoCorrect={false}
          style={[styles.searchField, { color: c.text }]}
        />
        {search !== '' ? (
          <Pressable onPress={() => setSearch('')} hitSlop={8} accessibilityLabel={t('emojiPicker.clearSearch')}>
            <Icon name="edit-clear" size={16} color={c.tertiaryText} />
          </Pressable>
        ) : (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t('emojiPicker.tone')}
            onPress={() => setTones(!tones)}
            style={styles.tab}
          >
            <Text style={styles.tabIcon}>{tints[tone]}</Text>
          </Pressable>
        )}
      </View>
      {tones && (
        <View style={{ flexDirection: 'row', justifyContent: 'space-evenly' }}>
          {tints.map((glyph, i) => (
            <Pressable
              key={glyph}
              style={styles.tab}
              accessibilityRole="button"
              accessibilityState={{ selected: i === tone }}
              onPress={() => {
                setTone(i);
                setTones(false);
              }}
            >
              <Text style={styles.tabIcon}>{glyph}</Text>
            </Pressable>
          ))}
        </View>
      )}
      <FlatList
        key={(query || active) + '-' + columns}
        data={rows}
        keyExtractor={(_, index) => String(index)}
        keyboardShouldPersistTaps="always"
        initialNumToRender={8}
        windowSize={5}
        removeClippedSubviews
        contentContainerStyle={styles.grid}
        ListEmptyComponent={
          <Text style={[styles.empty, { color: c.tertiaryText }]}>{t('emojiPicker.empty')}</Text>
        }
        renderItem={({ item }) =>
          'title' in item ? (
            <Text style={{ color: c.secondaryText, paddingHorizontal: 10, fontFamily: FONTS.bodyBold }}>
              {t(item.title)}
            </Text>
          ) : (
            <View style={{ flexDirection: 'row' }}>{item.cells.map(cell)}</View>
          )
        }
      />
      {!query && height > 170 && (
        <ScrollView
          horizontal
          keyboardShouldPersistTaps="always"
          showsHorizontalScrollIndicator={false}
          style={{ flexGrow: 0, borderTopWidth: 1, borderTopColor: c.softBorder }}
        >
          {tabs.map((o) => (
            <Pressable
              key={o.key}
              onPress={() => setTab(o.key)}
              style={styles.tab}
              accessibilityRole="tab"
              accessibilityLabel={t(o.labelKey)}
              accessibilityState={{ selected: active === o.key }}
            >
              <Icon name={o.icon} size={19} color={active === o.key ? c.cyan : c.secondaryText} />
              {active === o.key && <View style={[styles.underline, { backgroundColor: c.cyan }]} />}
            </Pressable>
          ))}
        </ScrollView>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  panel: { borderTopWidth: StyleSheet.hairlineWidth, overflow: 'hidden' },
  search: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 8,
    marginHorizontal: 10,
    marginTop: 8,
    marginBottom: 4,
    paddingVertical: 4,
    paddingHorizontal: 12,
    borderRadius: 12,
  },
  searchField: { flex: 1, fontFamily: FONTS.body, fontSize: 15, paddingVertical: 9 },
  tab: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  tabIcon: { fontSize: 20 },
  underline: { position: 'absolute', bottom: 1, height: 2, width: 22, borderRadius: 1 },
  grid: { paddingHorizontal: 2, paddingBottom: 8 },
  case: { alignItems: 'center', justifyContent: 'center' },
  glyph: { fontSize: 26 },
  customImage: { width: 28, height: 28 },
  empty: { textAlign: 'center', marginTop: 24, fontFamily: FONTS.body, fontSize: 14 },
});
