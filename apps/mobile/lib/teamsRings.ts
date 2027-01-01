import { SERVER_RING_MS, type CallSignal } from '@rocket-vibe/provider-api/calls';
import type { DdpEvent } from '@rocket-vibe/provider-api/ddp';
import type { Provider } from '@rocket-vibe/provider-api/provider';
import { CALL_COLLECTION, type CallPush } from '@rocket-vibe/provider-teams/trouter';

type Source = Pick<Provider, 'identity' | 'callSignal'> & {
  calls?: Pick<NonNullable<Provider['calls']>, 'decline' | 'answerExternal'>;
};
type Ring = Extract<CallSignal, { kind: 'ring' }> & {
  id: string;
  origin: string;
  user: string;
  until: number;
  answering: boolean;
  replacing?: string;
};

type Answer = NonNullable<NonNullable<Source['calls']>['answerExternal']>;
type Active = { id: string; replace: (ring: Ring, answer: Answer) => Promise<void> };

type Invitation = { ring: Ring; event: DdpEvent; source: Source; waited: boolean };

type System = {
  id(): string;
  enabled(origin: string): boolean;
  show(ring: Ring, remaining: number): void;
  dismiss(id: string): void;
  missed(ring: Ring): void;
  declineFailed(): void;
};

export class TeamsRings {
  private active: Active | null = null;
  private switching = false;
  private current: Invitation | null = null;
  private readonly waiting = new Map<string, Invitation>();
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

  inCall(id: string, replace: Active['replace']): () => void {
    const active = { id, replace };
    this.active = active;
    this.retarget(id);
    return () => {
      if (this.active !== active) return;
      this.active = null;
      this.retarget(undefined);
    };
  }

  private retarget(replacing: string | undefined): void {
    const pending = this.current;
    if (!pending || pending.ring.answering || pending.ring.replacing === replacing) return;
    this.dismiss();
    pending.waited = true;
    pending.ring = { ...pending.ring, id: this.system.id(), replacing };
    this.refresh();
  }

  async answerWaiting(id: string): Promise<void> {
    const current = this.current;
    const active = this.active;
    if (!current || current.ring.id !== id || !active || current.ring.replacing !== active.id || this.switching) return;
    if (current.ring.declineOnly || current.ring.answering) return;
    if (current.ring.until <= Date.now()) return this.clear(true);
    const source = this.front && this.matches(this.front) ? this.front : current.source;
    if (source !== current.source) source.callSignal?.(current.event);
    const answer = source.calls?.answerExternal;
    this.switching = true;
    this.clear();
    try {
      if (!answer) throw new Error('call_not_answerable');
      await active.replace(current.ring, answer);
    } finally {
      this.switching = false;
      this.advance();
    }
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

  private matches(source: Source | null, ring = this.read()): boolean {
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
      const pending = this.waiting.get(key);
      if (pending) {
        this.waiting.delete(key);
        pending.source.callSignal?.(event);
        if (!push.answeredElsewhere) this.system.missed(pending.ring);
        return;
      }
      const current = this.current;
      if (current && this.matches(source) && (push.callId === null || push.callId === current.ring.messageId)) {
        current.source.callSignal?.(event);
        this.clear(!push.answeredElsewhere);
      }
      return;
    }
    if (this.seen.has(key) || this.ended.has(key) || this.waiting.has(key)) return;
    if (source !== this.front && !this.system.enabled(origin)) return;
    const occupied = new Set<string>();
    if ((this.active || this.current || this.switching) && push.thread) occupied.add(push.thread);
    for (const invitation of [this.current, ...this.waiting.values()]) {
      const active = invitation?.ring;
      if (active && active.origin === origin && active.user === user) occupied.add(active.rid);
    }
    const signal = source.callSignal?.(event, occupied);
    if (signal?.kind !== 'ring') return;
    this.seen.add(key);
    if (this.seen.size > 200) this.seen.delete(this.seen.values().next().value!);
    const ring = { ...signal, id: this.system.id(), origin, user, until: Date.now() + SERVER_RING_MS, answering: false };
    const next = { ring, source, event, waited: this.current !== null || this.switching };
    if (next.waited) this.waiting.set(key, next);
    else this.display(next);
  }

  private display(next: Invitation): void {
    if (this.active) next.ring = { ...next.ring, replacing: this.active.id };
    this.current = next;
    this.timer = setTimeout(() => this.clear(true), next.ring.until - Date.now());
    this.refresh();
  }

  refresh(): void {
    for (const [key, { ring }] of this.waiting) {
      if (!this.matches(this.front, ring) && !this.system.enabled(ring.origin)) this.waiting.delete(key);
    }
    const ring = this.read();
    if (!ring) return;
    const remaining = ring.until - Date.now();
    const local = this.matches(this.front);
    if (remaining <= 0) return this.clear(true);
    if (!local && !ring.answering && !this.system.enabled(ring.origin)) return this.clear();
    if (local || ring.answering) this.dismiss();
    else if (!this.notification) {
      this.notification = ring.id;
      this.system.show(ring, remaining);
    }
    this.emit();
  }

  forget(source: Source): void {
    for (const [key, next] of this.waiting) if (next.source === source) this.waiting.delete(key);
    if (this.current?.source === source) this.clear();
  }

  decline(id: string): void {
    const current = this.current;
    if (!current || current.ring.id !== id || current.ring.answering) return;
    this.clear();
    if (current.ring.until > Date.now()) void current.source.calls?.decline?.(current.ring.callId).catch(() => this.system.declineFailed());
  }

  accept(id: string): boolean {
    const current = this.current;
    if (!current || current.ring.id !== id || current.ring.answering || current.ring.declineOnly || current.ring.replacing) return false;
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
    if (current.source !== source) source.callSignal?.(current.event);
    this.clear();
    return true;
  }

  private dismiss(): void {
    if (this.notification) this.system.dismiss(this.notification);
    this.notification = null;
  }

  private clear(missed = false): void {
    clearTimeout(this.timer);
    const previous = this.current;
    this.current = null;
    this.dismiss();
    if (missed && previous && (previous.waited || previous.ring.replacing) && !previous.ring.answering) this.system.missed(previous.ring);
    if (this.switching) this.emit();
    else this.advance();
  }

  private advance(): void {
    for (const [key, next] of this.waiting) {
      this.waiting.delete(key);
      const { ring } = next;
      if (!this.matches(this.front, ring) && !this.system.enabled(ring.origin)) continue;
      if (ring.until > Date.now()) return this.display(next);
      this.system.missed(ring);
    }
    this.emit();
  }

  private emit(): void {
    for (const listener of this.listeners) listener();
  }
}
