/**
 * Whether the account's live socket stays open: always with the app in front,
 * and behind it (another app, a locked phone, a system dialog) for as long as a
 * call is signalled over that socket. Node-pure.
 */
export class CallLink {
  private calls = 0;
  private behind = false;
  private readonly listeners = new Set<() => void>();

  /** The socket is wanted. */
  get open(): boolean {
    return !this.behind || this.calls > 0;
  }

  /** Timers must go on behind another app. */
  get awake(): boolean {
    return this.calls > 0;
  }

  /** A call begins, from the tap that places or answers it; the function returned ends it, once. */
  hold(): () => void {
    this.calls += 1;
    this.tell();
    let held = true;
    return () => {
      if (!held) return;
      held = false;
      this.calls -= 1;
      this.tell();
    };
  }

  /** React Native's app state; the ones between front and behind change nothing. */
  seen(appState: string): void {
    if (appState !== 'active' && appState !== 'background') return;
    this.behind = appState === 'background';
    this.tell();
  }

  onChange(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  }

  /** Resolves once no call holds the socket. */
  idle(): Promise<void> {
    if (!this.awake) return Promise.resolve();
    return new Promise((resolve) => {
      const stop = this.onChange(() => {
        if (this.awake) return;
        stop();
        resolve();
      });
    });
  }

  /** Runs `act` every `everyMs` for as long as a call holds the socket; returns what stops it. */
  during(everyMs: number, act: () => void): () => void {
    let timer: ReturnType<typeof setInterval> | null = null;
    const look = () => {
      if (this.awake) timer ??= setInterval(act, everyMs);
      else if (timer !== null) { clearInterval(timer); timer = null; }
    };
    const stop = this.onChange(look);
    look();
    return () => { stop(); if (timer !== null) clearInterval(timer); };
  }

  private tell(): void {
    for (const listener of [...this.listeners]) listener();
  }
}

/** The process's one, its calls being the voice engine's. */
export const callLink = new CallLink();
