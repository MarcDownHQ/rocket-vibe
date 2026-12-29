import { useRef, useState } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useReducedMotion } from 'react-native-reanimated';

import { codeBlock, link, toggleLines, toggleWrap, type Edited } from '../lib/formatting.ts';
import { ARROW_WIDTH, formatScroll } from './formatScroll.ts';
import { useT } from './i18n.ts';
import { Icon, type IconName } from './icon.tsx';
import { Tappable } from './tappable.tsx';
import { type Colors, FONTS } from './theme.ts';

type Apply = (text: string, start: number, end: number) => Edited;

/**
 * Which text the row writes: a message the servers' own `*bold*` and `~strike~`,
 * notes standard markdown, notes of a provider without inline marks blocks only.
 */
export type Marks = 'message' | 'notes';

type Format = {
  key: 'format.bold' | 'format.italic' | 'format.strike' | 'format.heading' | 'format.code' | 'format.link' | 'format.codeBlock' | 'format.quote' | 'format.bullets' | 'format.numbers';
  /** Text, or the desktop's icon where it draws one (link, bullets, numbers). */
  glyph: string | { icon: IconName };
  style?: object;
  apply: Apply;
};

/** The buttons, in the desktop toolbar's order (`rv-gtk/src/composer.rs::toolbar`). */
function formats(marks: Marks): readonly Format[] {
  const message = marks === 'message';
  const heading: Format[] = message ? [] : [{ key: 'format.heading', glyph: 'H', apply: (x, s, e) => toggleLines(x, s, e, 'heading') }];
  const inline: Format[] = [
    { key: 'format.bold', glyph: 'B', style: { fontWeight: '700' }, apply: (x, s, e) => toggleWrap(x, s, e, message ? '*' : '**') },
    { key: 'format.italic', glyph: 'I', style: { fontStyle: 'italic' }, apply: (x, s, e) => toggleWrap(x, s, e, '_') },
    { key: 'format.strike', glyph: 'S', style: { textDecorationLine: 'line-through' }, apply: (x, s, e) => toggleWrap(x, s, e, message ? '~' : '~~') },
  ];
  const inlineAfter: Format[] = [
    { key: 'format.link', glyph: { icon: 'link' }, apply: link },
    { key: 'format.code', glyph: '</>', apply: (x, s, e) => toggleWrap(x, s, e, '`') },
  ];
  return [
    ...inline,
    ...heading,
    ...inlineAfter,
    { key: 'format.codeBlock', glyph: '{ }', apply: codeBlock },
    { key: 'format.quote', glyph: '“', apply: (x, s, e) => toggleLines(x, s, e, 'quote') },
    { key: 'format.bullets', glyph: { icon: 'view-list-bullet' }, apply: (x, s, e) => toggleLines(x, s, e, 'bullet') },
    { key: 'format.numbers', glyph: { icon: 'view-list-ordered' }, apply: (x, s, e) => toggleLines(x, s, e, 'numbered') },
  ];
}

export function FormatRow({ marks, c, apply }: { marks: Marks; c: Colors; apply: (edit: Apply) => void }) {
  const t = useT();
  const scroll = useRef<ScrollView>(null);
  const reducedMotion = useReducedMotion();
  const [width, setWidth] = useState(0);
  const [content, setContent] = useState(0);
  const [offset, setOffset] = useState(0);
  const targets = formatScroll(width, content, offset);

  function arrow(direction: 'previous' | 'next') {
    if (!targets) return null;
    const x = targets[direction];
    return (
      <Tappable
        accessibilityRole="button"
        accessibilityLabel={t(direction === 'previous' ? 'format.previous' : 'format.next')}
        disabled={x === null}
        onPress={() => x !== null && scroll.current?.scrollTo({ x, animated: !reducedMotion })}
        style={styles.arrow}
        android_ripple={{ color: c.ripple }}
      >
        <Icon
          name="go-previous"
          color={x === null ? c.tertiaryText : c.text}
          style={direction === 'next' && styles.next}
        />
      </Tappable>
    );
  }

  return (
    <View style={styles.bar} onLayout={(e) => setWidth(e.nativeEvent.layout.width)}>
      {arrow('previous')}
      <ScrollView
        ref={scroll}
        horizontal
        keyboardShouldPersistTaps="always"
        showsHorizontalScrollIndicator={false}
        onContentSizeChange={(w) => setContent(w)}
        onScroll={(e) => setOffset(e.nativeEvent.contentOffset.x)}
        onMomentumScrollEnd={(e) => setOffset(e.nativeEvent.contentOffset.x)}
        scrollEventThrottle={16}
        style={styles.scroll}
        contentContainerStyle={styles.formatRow}
      >
        {formats(marks).map((f) => (
          <Tappable
            key={f.key}
            onPress={() => apply(f.apply)}
            accessibilityRole="button"
            accessibilityLabel={t(f.key)}
            android_ripple={{ color: c.ripple, borderless: true }}
            style={[styles.formatButton, { borderColor: c.border }]}
          >
            {typeof f.glyph === 'string' ? (
              <Text style={[styles.formatGlyph, f.style, { color: c.text }]}>{f.glyph}</Text>
            ) : (
              <Icon name={f.glyph.icon} size={17} color={c.text} />
            )}
          </Tappable>
        ))}
      </ScrollView>
      {arrow('next')}
    </View>
  );
}

const styles = StyleSheet.create({
  bar: { flexDirection: 'row', alignItems: 'center' },
  scroll: { flex: 1 },
  arrow: { width: ARROW_WIDTH, height: 44, alignItems: 'center', justifyContent: 'center' },
  next: { transform: [{ scaleX: -1 }] },
  formatRow: { gap: 6, paddingHorizontal: 12, paddingTop: 6, paddingBottom: 6 },
  formatButton: { minWidth: 38, height: 34, borderRadius: 10, borderWidth: StyleSheet.hairlineWidth, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 8 },
  formatGlyph: { fontFamily: FONTS.bodySemi, fontSize: 15 },
});
