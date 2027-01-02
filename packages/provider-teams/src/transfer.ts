import { callback, callingUrl, type Caller, type Doc, type LegLinks } from './calling.ts';
import { pushedBody } from './gzip.ts';
import type { LocalHold } from './hold.ts';

export type TransferPhase = 'idle' | 'waiting' | 'calling' | 'failed' | 'transferred' | 'unknown' | 'ended';
export type TransferRequest = { id: string; url: string; body: Doc };

export class BlindTransfer {
  private state: TransferPhase = 'idle';
  private id = '';
  private route = '';
  private deadline: number | null = null;
  private readonly newId: () => string;

  constructor(newId: () => string) {
    this.newId = newId;
  }

  get phase(): TransferPhase { return this.state; }
  get deadlineMs(): number | null { return this.deadline; }

  begin(caller: Caller, connectedPeer: string | null, leg: LegLinks, hold: LocalHold, target: string, nowMs: number): TransferRequest | null {
    if (!connectedPeer || (this.state !== 'idle' && this.state !== 'failed') || hold.phase !== 'held'
      || !/^8:orgid:[a-zA-Z0-9][a-zA-Z0-9-]*$/.test(target) || target.toLowerCase() === caller.mri.toLowerCase()
      || target.toLowerCase() === connectedPeer.toLowerCase() || !leg.transfer || !callingUrl(leg.transfer)) return null;

    const id = this.newId();
    const attempt = { ...caller, random: id };
    const body = { callTransfer: {
      target: { id: target },
      transferor: { details: {
        id: caller.mri, endpointId: caller.endpoint, participantId: caller.participant, languageId: 'en-US',
      }, authorizationToken: null },
      links: {
        transferAcceptance: callback(attempt, 'call/transferAcceptance/'),
        transferCompletion: callback(attempt, 'call/transferCompletion/'),
      },
      transferContext: { customContext: { callDetails: {} } },
    } };
    this.route = `callAgent/${caller.endpoint}/${id}/call/`;
    this.id = id;
    this.state = 'waiting';
    this.deadline = nowMs + 30_000;
    return { id, url: leg.transfer, body };
  }

  refused(id: string): TransferPhase | null {
    if (this.state !== 'waiting' || this.id !== id) return null;
    return this.finish('failed');
  }

  push(envelope: Doc, nowMs: number): TransferPhase | null {
    if (this.deadline === null || typeof envelope.url !== 'string') return null;
    const url = envelope.url.split('?')[0]!.replace(/\/+$/, '');
    const at = url.lastIndexOf(this.route);
    if (at < 0 || (at > 0 && url[at - 1] !== '/')) return null;
    const expired = this.expire(nowMs);
    if (expired) return expired;
    const path = url.slice(at + this.route.length);
    const body = pushedBody(envelope);
    if (!body) return null;
    const accepted = body.transferAcceptance;
    if (path === 'transferAcceptance' && this.state === 'waiting'
      && accepted !== null && typeof accepted === 'object' && !Array.isArray(accepted)) {
      this.state = 'calling';
      this.deadline = nowMs + 60_000;
      return this.state;
    }
    if (path === 'transferCompletion' && 'transferCompletion' in body) {
      return this.finish((body.transferCompletion as Doc | null)?.code === 0 ? 'transferred' : 'failed');
    }
    return null;
  }

  expire(nowMs: number): TransferPhase | null {
    if (this.deadline === null || nowMs < this.deadline) return null;
    return this.finish(this.state === 'calling' ? 'unknown' : 'failed');
  }

  peerEnded(): TransferPhase | null {
    return this.finish(this.state === 'calling' ? 'transferred' : 'ended');
  }

  leave(): TransferPhase | null {
    return this.finish('ended');
  }

  private finish(outcome: TransferPhase): TransferPhase | null {
    if (this.state === 'transferred' || this.state === 'unknown' || this.state === 'ended') return null;
    this.state = outcome;
    this.deadline = null;
    return outcome;
  }
}
