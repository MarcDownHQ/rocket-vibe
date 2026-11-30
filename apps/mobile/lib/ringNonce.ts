/**
 * The nonce a ring's answer link carries (`modules/voice`, `VoiceRinging`):
 * consumed once natively, so a route rendered twice reuses the first answer.
 */
const answers = new Map<string, Promise<boolean>>();
const KEPT = 32;

export function isRingNonce(value: unknown): value is string {
  return typeof value === 'string' && /^[0-9a-f]{32}$/.test(value);
}

export function consumeRingNonce(value: unknown, consume: ((nonce: string) => Promise<boolean>) | undefined): Promise<boolean> {
  if (!isRingNonce(value) || consume === undefined) return Promise.resolve(false);
  const known = answers.get(value);
  if (known !== undefined) return known;
  const answer = consume(value).then((ok) => ok === true, () => false);
  answers.set(value, answer);
  if (answers.size > KEPT) answers.delete(answers.keys().next().value!);
  return answer;
}
