import keywords from '../assets/emoji-keywords.json' with { type: 'json' };
import { completeEmoji, type SuggestionEmoji } from '../lib/emojiCompletion.ts';
import { codesEmojiStandard, unicodeOfShortcode } from '../lib/emojis.ts';

const words = Object.entries(keywords);

export function findEmoji(
  query: string,
  customs: readonly string[],
  tone = 0,
  allowed?: (code: string) => boolean,
  limit = 300,
): SuggestionEmoji[] {
  const name = query
    .trim()
    .replace(/^:+|:+$/g, '')
    .toLowerCase();
  if (!name) return [];
  const matches = completeEmoji(name, codesEmojiStandard(), customs, limit);
  const term = name
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replaceAll('œ', 'oe');

  const seen = new Set(matches.map((item) => item.code));
  for (const [code, terms] of words) {
    if (term.length < 2 || matches.length >= limit) break;
    if (!seen.has(code) && (terms.startsWith(term) || terms.includes(' ' + term))) {
      matches.push({ code, type: 'standard' });
    }
  }
  const shown = new Map<string, SuggestionEmoji>();
  for (const match of matches) {
    const code = match.type === 'custom' ? match.code : toned(match.code, tone, allowed);
    shown.set(match.type + ':' + code, { ...match, code });
  }
  return [...shown.values()];
}

export function toned(code: string, tone: number, allowed?: (code: string) => boolean): string {
  const variant = code + '_tone' + tone;
  return tone > 0 && unicodeOfShortcode(variant) && (!allowed || allowed(variant)) ? variant : code;
}

export function withRecent(list: readonly SuggestionEmoji[], pick: SuggestionEmoji): SuggestionEmoji[] {
  return [pick, ...list.filter((item) => item.type !== pick.type || item.code !== pick.code)].slice(0, 14);
}

export function readRecents(raw: string | null): Map<string, SuggestionEmoji[]> {
  const result = new Map<string, SuggestionEmoji[]>();
  try {
    const data: unknown = JSON.parse(raw ?? '{}');
    if (typeof data !== 'object' || data === null) return result;
    for (const [account, items] of Object.entries(data)) {
      if (!Array.isArray(items)) continue;
      result.set(
        account,
        items
          .filter(
            (it): it is SuggestionEmoji =>
              typeof it?.code === 'string' && (it.type === 'custom' || it.type === 'standard'),
          )
          .slice(0, 14),
      );
    }
  } catch {
    return result;
  }
  return result;
}
