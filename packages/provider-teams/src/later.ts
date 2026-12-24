const WAITS = [2, 5, 15, 30];

/** A pass Teams put off or lost, run again by itself while the account is
 *  connected; a reconnection runs it anyway. */
export class Later {
  private timer: ReturnType<typeof setTimeout> | null = null;
  private passes = 0;
  private readonly run: () => void;
  private readonly online: () => boolean;
  private readonly unit: number;

  constructor(run: () => void, online: () => boolean = () => true, unit = 1000) {
    this.run = run;
    this.online = online;
    this.unit = unit;
  }

  again(asked: number | null): void {
    if (this.timer !== null) clearTimeout(this.timer);
    const seconds = Math.max(asked ?? 0, WAITS[Math.min(this.passes++, WAITS.length - 1)]!);
    this.timer = setTimeout(() => { this.timer = null; if (this.online()) this.run(); }, seconds * this.unit);
  }

  done(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.passes = 0;
  }
}
