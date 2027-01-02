import type { TransferAction, TransferControl, TransferState } from '@rocket-vibe/provider-api/calls';
import type { Caller, Doc, LegLinks } from './calling.ts';
import type { LocalHold } from './hold.ts';
import { BlindTransfer, type TransferPhase } from './transfer.ts';

export type TransferCall = {
  caller: Caller;
  leg: () => LegLinks;
  peer: () => string | null;
  id: () => string;
  postTransfer: (url: string, body: Doc, signal: AbortSignal) => Promise<Doc>;
  finishTransfer: (reason: 'transferred' | 'transfer_unknown') => void;
};

export class TransferSession {
  private readonly call: TransferCall;
  private readonly control: TransferControl;
  private readonly hold: LocalHold;
  private readonly transfer: BlindTransfer;
  private readonly unlisten: () => void;
  private timer?: ReturnType<typeof setTimeout>;
  private request?: AbortController;
  private state: TransferState | null = null;

  constructor(call: TransferCall, control: TransferControl, hold: LocalHold, beginHold: () => void) {
    this.call = call;
    this.control = control;
    this.hold = hold;
    this.transfer = new BlindTransfer(call.id);
    this.unlisten = control.listen(action => this.act(action, beginHold));
  }

  get pending(): boolean {
    return this.transfer.phase === 'waiting' || this.transfer.phase === 'calling';
  }

  private show(state: TransferState | null): void {
    this.state = state;
    this.control.show(state);
  }

  refresh(available: boolean): void {
    if (this.pending) return;
    const leg = this.call.leg();
    const peer = available && leg.hold && leg.transfer ? this.call.peer() : null;
    if (!peer) return this.show(null);
    const phase = this.hold.phase;
    if (this.state?.peer === peer) {
      if (this.state.phase === 'preparing' && (phase === 'preparing' || phase === 'holding')) return;
      if (phase === 'held') {
        if (this.state.phase === 'preparing') this.show({ phase: 'choosing', peer });
        return;
      }
    }
    this.show(phase === 'live' || phase === 'held' ? { phase: 'available', peer } : null);
  }

  private act(action: TransferAction, beginHold: () => void): void {
    const state = this.state;
    if (!state || this.pending || this.hold.phase === 'ended' || state.peer !== this.call.peer()) return;
    const peer = state.peer;
    if (action.kind === 'cancel') {
      this.state = null;
      this.refresh(true);
    } else if (action.kind === 'choose' && (state.phase === 'available' || state.phase === 'failed')) {
      if (this.hold.phase === 'held') return this.show({ phase: 'choosing', peer });
      this.show({ phase: 'preparing', peer });
      beginHold();
    } else if (action.kind === 'send' && (state.phase === 'choosing' || state.phase === 'failed')) {
      const post = this.transfer.begin(this.call.caller, peer, this.call.leg(), this.hold, action.target, Date.now());
      if (!post) return;
      const request = this.request = new AbortController();
      this.schedule();
      this.show({ phase: 'waiting', peer, target: action.target });
      void this.call.postTransfer(post.url, post.body, request.signal).catch(() => this.apply(this.transfer.refused(post.id)));
    }
  }

  private schedule(): void {
    clearTimeout(this.timer);
    const deadline = this.transfer.deadlineMs;
    if (deadline === null) return;
    this.timer = setTimeout(() => {
      const result = this.transfer.expire(Date.now());
      if (result) this.apply(result);
      else this.schedule();
    }, Math.max(0, deadline - Date.now()));
  }

  private apply(result: TransferPhase | null): void {
    const state = this.state;
    if (!state || !('target' in state) || !result || result === 'idle' || result === 'ended') return;
    this.schedule();
    if (!this.pending) this.request?.abort();
    this.show({ ...state, phase: result });
    if (result === 'transferred' || result === 'unknown') {
      this.call.finishTransfer(result === 'unknown' ? 'transfer_unknown' : 'transferred');
    }
  }

  push(envelope: Doc): void {
    if (this.pending) this.apply(this.transfer.push(envelope, Date.now()));
  }

  peerEnded(): 'transferred' | 'transfer_unknown' | null {
    if (this.transfer.phase !== 'calling' || !this.state || !('target' in this.state)) return null;
    const expired = this.transfer.expire(Date.now());
    if (!expired) this.transfer.peerEnded();
    this.show({ ...this.state, phase: expired ? 'unknown' : 'transferred' });
    return expired ? 'transfer_unknown' : 'transferred';
  }

  stop(): void {
    this.unlisten();
    clearTimeout(this.timer);
    this.request?.abort();
    if (this.transfer.leave()) this.show(null);
  }
}
