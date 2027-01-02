import type { HoldAction, HoldControl, HoldState } from '@rocket-vibe/provider-api/calls';
import type { Doc, Sending } from './calling.ts';
import { LocalHold, type HoldRequest } from './hold.ts';
import { TransferSession, type TransferCall } from './transferControl.ts';

type Call = TransferCall & {
  sending: () => Sending;
  send: (request: HoldRequest) => Promise<{ ok: Doc } | { error: number }>;
  end: (reason: 'remote_ended' | 'connect_failed') => void;
  refreshPeer: () => void;
};

const MEDIA_LIMIT = 2000;
const PEER_GRACE = 2000;

/** Runs outside the call's serial offer queue. A media stop or a Teams reply may itself need that queue. */
export class HoldSession {
  private readonly hold = new LocalHold();
  transfer?: TransferSession;
  private readonly control: HoldControl;
  private readonly call: Call;
  private unlisten?: () => void;
  private since: number | null = null;
  private shareEnded = false;
  private camera = false;
  private replaced = false;
  private confirmingReplacement = false;
  private restoring = false;
  private mediaTimer?: ReturnType<typeof setTimeout>;
  private shareTimer?: ReturnType<typeof setTimeout>;
  private peerTimer?: ReturnType<typeof setTimeout>;
  private ready?: () => void;

  constructor(control: HoldControl, call: Call) {
    this.control = control;
    this.call = call;
  }

  get silent(): boolean { return this.hold.silent || this.replaced || this.restoring; }
  get suppressPeer(): boolean { return this.silent || this.peerTimer !== undefined; }

  sending(now: Sending): Sending {
    return this.silent ? { camera: this.camera, screen: false } : now;
  }

  start(replaced: boolean): void {
    this.replaced = replaced;
    if (replaced) {
      this.confirmingReplacement = true;
      void this.media(true, () => {
        this.confirmingReplacement = false;
        this.show();
      });
    }
    if (this.control.transfer) {
      this.transfer = new TransferSession(this.call, this.control.transfer, this.hold, () => this.act('hold'));
    }
    this.unlisten = this.control.listen(action => this.act(action));
    this.show();
  }

  stop(): void {
    this.hold.end();
    this.transfer?.stop();
    this.unlisten?.();
    this.unlisten = undefined;
    clearTimeout(this.mediaTimer);
    clearTimeout(this.shareTimer);
    clearTimeout(this.peerTimer);
    this.ready = undefined;
    this.control.show(null);
  }

  show(): void {
    const phase = this.hold.phase;
    if (phase === 'ended') return;
    const available = !this.replaced && !this.restoring;
    const canHold = available && this.hold.canHold(this.call.peer() !== null, this.call.leg());
    this.transfer?.refresh(available);
    if (!this.silent && !canHold) return this.control.show(null);
    const shown: HoldState['phase'] = this.restoring ? 'resuming' :
      this.confirmingReplacement || phase === 'preparing' ? 'holding' : this.replaced ? 'replaced' : phase;
    this.control.show({ phase: shown, since: this.since, shareEnded: this.shareEnded, canHold });
  }

  private act(action: HoldAction): void {
    if (this.transfer?.pending || this.hold.phase === 'ended' || this.restoring || this.confirmingReplacement) return;
    if (action === 'back' && (this.replaced || this.hold.phase === 'holdFailed')) {
      this.hold.backToCall();
      this.restore();
    } else if (action === 'resume') {
      const request = this.hold.resume(this.call.caller);
      if (request) void this.post(request);
    } else if (action === 'hold' && !this.replaced) {
      const id = this.hold.begin(this.call.peer() !== null, this.call.leg());
      if (id === null) return;
      clearTimeout(this.peerTimer);
      this.peerTimer = undefined;
      const { camera, screen: sharing } = this.call.sending();
      this.camera ||= camera;
      this.shareEnded ||= sharing;
      let waiting = sharing;
      let quiet = false;
      const prepare = () => {
        if (!quiet || waiting || this.hold.phase !== 'preparing') return;
        this.ready = undefined;
        const request = this.hold.prepared(id, this.call.peer() !== null, this.call.caller, this.call.leg());
        if (request) void this.post(request);
        else this.show();
      };
      if (sharing) {
        this.ready = () => { waiting = false; prepare(); };
        this.shareTimer = setTimeout(() => this.shareStopped(), MEDIA_LIMIT);
      }
      void this.media(true, () => { quiet = true; prepare(); });
      this.call.refreshPeer();
      this.show();
    }
  }

  shareStopped(): void {
    clearTimeout(this.shareTimer);
    this.ready?.();
  }

  private async media(held: boolean, confirmed: () => void): Promise<void> {
    this.mediaTimer = setTimeout(() => this.call.end('connect_failed'), MEDIA_LIMIT);
    let ok = false;
    try {
      ok = await this.control.setHeld(held);
    } catch {
      ok = false;
    }
    clearTimeout(this.mediaTimer);
    if (this.hold.phase === 'ended') return;
    if (!ok) return this.call.end('connect_failed');
    confirmed();
  }

  private async post(request: HoldRequest): Promise<void> {
    this.show();
    const result = await this.call.send(request);
    if (!this.unlisten) return;
    const next = this.hold.reply(request.id, result, this.call.caller);
    const phase = this.hold.phase;
    if (phase === 'ended') return this.call.end('remote_ended');
    if (phase === 'live') return this.restore();
    if (phase === 'held' || next) this.since = Date.now();
    if (next) return this.post(next);
    this.show();
  }

  private restore(): void {
    this.restoring = true;
    this.show();
    void this.media(false, () => {
      this.restoring = this.replaced = this.shareEnded = this.camera = false;
      this.since = null;
      this.peerTimer = setTimeout(() => {
        this.peerTimer = undefined;
        this.call.refreshPeer();
      }, PEER_GRACE);
      this.show();
    });
  }
}
