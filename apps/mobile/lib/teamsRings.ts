import { SERVER_RING_MS, type CallSignal } from '@rocket-vibe/provider-api/calls';
import type { DdpEvent } from '@rocket-vibe/provider-api/ddp';
import type { Provider } from '@rocket-vibe/provider-api/provider';
import { CALL_COLLECTION, type CallPush } from '@rocket-vibe/provider-teams/trouter';

type Source = Pick<Provider, 'identity' | 'callSignal'> & {
  calls?: Pick<NonNullable<Provider['calls']>, 'decline'>;
};
type Ring = Extract<CallSignal, { kind: 'ring' }> & {
  id: string;
  origin: string;
  user: string;
  until: number;
  answering: boolean;
};

type System = {
  id(): string;
  enabled(origin: string): boolean;
  show(ring: Ring, remaining: number): void;
  dismiss(id: string): void;
};

export class TeamsRings {
  private current: { ring: Ring; event: DdpEvent; source: Source } | null = null;
  private front: Source | null = null;
  private notification: string | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private readonly seen = new Set<string>();
  private readonly ended = new Set<string>();
  private readonly listeners = new Set<() => void>();
  private readonly system: System;

  constructor(system: System) {
    this.system = system;
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  read = () => this.current?.ring ?? null;

  prompt = () => {
    const ring = this.read();
    return ring && !ring.answering && this.matches(this.front) ? ring : null;
  };

  private matches(source: Source | null): boolean {
    const ring = this.read();
    return ring !== null && source?.identity.kind === 'teams' && source.identity.origin === ring.origin && source.identity.accountId === ring.user;
  }

  foreground(source: Source | null): void {
    this.front = source;
    this.refresh();
  }

  receive(source: Source, event: DdpEvent): void {
    if (source.identity.kind !== 'teams' || event.collection !== CALL_COLLECTION) return;
    const push = event.args[0] as CallPush;
    const { origin, accountId: user } = source.identity;
    const key = JSON.stringify([origin, user, push.callId]);
    if (push.kind === 'moved') {
      if (push.callId !== null) {
        this.ended.add(key);
        if (this.ended.size > 200) this.ended.delete(this.ended.values().next().value!);
      }
      source.callSignal?.(event);
      if (this.current && this.matches(source) && (push.callId === null || push.callId === this.current.ring.messageId)) {
        if (source !== this.current.source) this.current.source.callSignal?.(event);
        this.clear();
      }
      return;
    }
    if (this.current || this.seen.has(key) || this.ended.has(key)) return;
    if (source !== this.front && !this.system.enabled(origin)) return;
    const signal = source.callSignal?.(event);
    if (signal?.kind !== 'ring') return;
    this.seen.add(key);
    if (this.seen.size > 200) this.seen.delete(this.seen.values().next().value!);
    const ring = { ...signal, id: this.system.id(), origin, user, until: Date.now() + SERVER_RING_MS, answering: false };
    this.current = { ring, source, event };
    this.timer = setTimeout(() => this.clear(), SERVER_RING_MS);
    this.refresh();
  }

  refresh(): void {
    const ring = this.read();
    if (!ring) return;
    const remaining = ring.until - Date.now();
    const local = this.matches(this.front);
    if (remaining <= 0 || (!local && !ring.answering && !this.system.enabled(ring.origin))) return this.clear();
    if (local || ring.answering) this.dismiss();
    else if (!this.notification) {
      this.notification = ring.id;
      this.system.show(ring, remaining);
    }
    this.emit();
  }

  forget(source: Source): void {
    if (this.current?.source === source) this.clear();
  }

  decline(id: string): void {
    const current = this.current;
    if (!current || current.ring.id !== id || current.ring.answering) return;
    this.clear();
    if (current.ring.until > Date.now()) void current.source.calls?.decline?.(current.ring.callId).catch(() => {});
  }

  accept(id: string): boolean {
    const current = this.current;
    if (!current || current.ring.id !== id || current.ring.answering || current.ring.declineOnly) return false;
    if (current.ring.until <= Date.now()) {
      this.clear();
      return false;
    }
    current.ring = { ...current.ring, answering: true };
    this.dismiss();
    this.emit();
    return true;
  }

  take(id: string, source: Source, room: string): boolean {
    const current = this.current;
    if (!current || !this.matches(source) || current.ring.id !== id || current.ring.rid !== room) return false;
    if (!current.ring.answering || current.ring.until <= Date.now()) return false;
    this.clear();
    if (current.source !== source) source.callSignal?.(current.event);
    return true;
  }

  private dismiss(): void {
    if (this.notification) this.system.dismiss(this.notification);
    this.notification = null;
  }

  private clear(): void {
    clearTimeout(this.timer);
    this.current = null;
    this.dismiss();
    this.emit();
  }

  private emit(): void {
    for (const listener of this.listeners) listener();
  }
}
