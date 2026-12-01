/**
 * The nonce a ring's answer link carries (`modules/voice`, `VoiceRinging`):
 * consumed once natively, so a route rendered twice in a row reuses the first
 * answer, and the same link fired again later is refused.
 */
const answers = new Map<string, { answer: Promise<boolean>; at: number }>();
const KEPT = 32;
const REUSE_MS = 5000;

export function isRingNonce(value: unknown): value is string {
  return typeof value === 'string' && /^[0-9a-f]{32}$/.test(value);
}

export function consumeRingNonce(
  value: unknown,
  consume: ((nonce: string) => Promise<boolean>) | undefined,
  now: () => number = Date.now,
): Promise<boolean> {
  if (!isRingNonce(value) || consume === undefined) return Promise.resolve(false);
  const known = answers.get(value);
  if (known !== undefined) return now() - known.at < REUSE_MS ? known.answer : Promise.resolve(false);
  const answer = consume(value).then((ok) => ok === true, () => false);
  answers.set(value, { answer, at: now() });
  if (answers.size > KEPT) answers.delete(answers.keys().next().value!);
  return answer;
}
