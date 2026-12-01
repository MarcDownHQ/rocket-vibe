/** Waits measured on a monotonic clock: setting the wall clock neither stretches nor skips them. */
const performanceNow = () => performance.now();
let source: () => number = performanceNow;

export function monotonicNow(): number {
  return source();
}

/** Tests only: `null` restores `performance.now()`. */
export function setMonotonicClock(clock: (() => number) | null): void {
  source = clock ?? performanceNow;
}

export class Cooldown {
  private until: number | null = null;
  start(ms: number): void {
    this.until = Number.isFinite(ms) && ms > 0 ? monotonicNow() + ms : null;
  }
  remaining(): number {
    if (this.until === null) return 0;
    const left = this.until - monotonicNow();
    if (left > 0) return left;
    this.until = null;
    return 0;
  }
  clear(): void {
    this.until = null;
  }
}

/** What is left of a deadline saved as a wall-clock instant, never more than `max`. */
export function savedWait(until: number, now: number, max: number): number {
  return Number.isFinite(until) && Number.isFinite(now) ? Math.min(max, Math.max(0, until - now)) : 0;
}

/** The server's clock from the response's `Date` header, else `fallback`: an epoch
 *  reset instant is turned into a wait against the clock that wrote it. */
export function responseNow(date: string | null, fallback: number): number {
  const parsed = date === null ? NaN : Date.parse(date);
  return Number.isFinite(parsed) ? parsed : fallback;
}
