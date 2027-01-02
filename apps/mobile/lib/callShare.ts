/**
 * This side's shared screen as the call can honestly name it: starting until it
 * gave a picture and, in a call whose provider has to take it (Teams), until the
 * provider did; then what ended it, when the person here did not. Mirrors
 * `Snapshot::share` in rv-core.
 */
import type { ShareEnd } from '@rocket-vibe/provider-api/calls';

export type Share = 'off' | 'starting' | 'on';
export type ShareNotice = ShareEnd | { why: 'blank' | 'ended' | 'localHold' };
export type ShareState = { taken: boolean; notice: ShareNotice | null };

export class CallShare {
  private vetted = false;
  private state: ShareState = { taken: true, notice: null };
  private readonly listeners = new Set<() => void>();

  /** A call began; `vetted` when its provider has to take a share. */
  begin(vetted: boolean): void {
    this.vetted = vetted;
    this.set({ taken: !vetted, notice: null });
  }

  /** The person here asks for a share, or drops what was said of the last one. */
  press(): void {
    this.set({ taken: !this.vetted, notice: null });
  }

  take(taken: boolean): void {
    this.set({ ...this.state, taken });
  }

  end(notice: ShareNotice): void {
    this.set({ taken: !this.vetted, notice });
  }

  readonly get = (): ShareState => this.state;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  private set(next: ShareState): void {
    if (next.taken === this.state.taken && next.notice === this.state.notice) return;
    this.state = next;
    for (const listener of [...this.listeners]) listener();
  }
}

export const callShare = new CallShare();

/** iOS tells `sharing` once its broadcast is captured, and no `pictured`. */
export function shareOf(engine: { sharing?: boolean; pictured?: boolean } | null, taken: boolean): Share {
  if (engine?.sharing !== true) return 'off';
  return taken && engine.pictured !== false ? 'on' : 'starting';
}
