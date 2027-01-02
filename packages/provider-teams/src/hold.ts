import { holdBody, resumeBody, resumeLink, type Caller, type Doc, type LegLinks } from './calling.ts';

export type HoldPhase = 'live' | 'preparing' | 'holding' | 'held' | 'resuming' | 'holdFailed' | 'resumeFailed' | 'ended';
export type HoldRequest = { id: number; url: string; body: Doc };

export class LocalHold {
  private state: HoldPhase = 'live';
  private id = 0;
  private resumeUrl: string | null = null;
  private queued = false;

  get phase(): HoldPhase { return this.state; }
  get silent(): boolean { return this.state !== 'live'; }

  canHold(connectedPair: boolean, leg: LegLinks): boolean {
    return connectedPair && leg.hold !== null && (this.state === 'live' || this.state === 'holdFailed');
  }

  begin(connectedPair: boolean, leg: LegLinks): number | null {
    if (!this.canHold(connectedPair, leg)) return null;
    this.state = 'preparing';
    return ++this.id;
  }

  prepared(id: number, connectedPair: boolean, caller: Caller, leg: LegLinks): HoldRequest | null {
    if (this.state !== 'preparing' || this.id !== id) return null;
    if (!connectedPair || !leg.hold) {
      this.state = 'holdFailed';
      this.queued = false;
      return null;
    }
    this.state = 'holding';
    return { id, url: leg.hold, body: holdBody(caller) };
  }

  resume(caller: Caller): HoldRequest | null {
    if (this.state === 'preparing' || this.state === 'holding') this.queued = true;
    if ((this.state !== 'held' && this.state !== 'resumeFailed') || !this.resumeUrl) return null;
    this.state = 'resuming';
    return { id: ++this.id, url: this.resumeUrl, body: resumeBody(caller) };
  }

  reply(id: number, result: { ok: Doc } | { error: number }, caller: Caller): HoldRequest | null {
    if (id !== this.id || (this.state !== 'holding' && this.state !== 'resuming')) return null;
    if ('error' in result && (result.error === 404 || result.error === 410)) {
      this.end();
    } else if (this.state === 'holding') {
      const queued = this.queued;
      this.queued = false;
      this.resumeUrl = 'ok' in result ? resumeLink(result.ok) : null;
      this.state = this.resumeUrl ? 'held' : 'holdFailed';
      if (queued && this.resumeUrl) return this.resume(caller);
    } else if ('error' in result) {
      this.state = 'resumeFailed';
    } else {
      this.state = 'live';
      this.resumeUrl = null;
    }
    return null;
  }

  backToCall(): void {
    if (this.state === 'holdFailed') this.state = 'live';
  }

  end(): void {
    this.state = 'ended';
    this.resumeUrl = null;
    this.queued = false;
  }
}
