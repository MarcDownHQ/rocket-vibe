/**
 * The hold music: a quiet saxophone loop while nobody else is in the call
 * (Settings > Voice), the desktop's `Snapshot::hold_music`.
 *
 * Node-pure: the engine's sound is injected.
 */
import type { VoiceSnapshot } from '../modules/voice/index.ts';

type Presence = Pick<VoiceSnapshot, 'state' | 'participants' | 'localHold'>;

/** Connected with nobody else in the call: this account on another device is no company. */
export function alone(s: Presence): boolean {
  if (s.state !== 'connected') return false;
  const me = s.participants.find((p) => p.local)?.identity;
  return s.participants.every((p) => p.local || p.identity === me);
}

/**
 * Plays while alone in a call that rings nobody (the ringback has the floor
 * then), unless turned off. A two-person call counts as ringing throughout:
 * it rings back, then ends with the other person.
 */
export function holdMusic(s: Presence, ringing: boolean, enabled: boolean): boolean {
  return enabled && !ringing && !s.localHold && alone(s);
}

/** Starts and stops the loop as the answer changes; only what it started, it stops. */
export class HoldMusic {
  private on = false;
  private readonly play: (on: boolean) => Promise<void>;

  constructor(play: (on: boolean) => Promise<void>) {
    this.play = play;
  }

  set(on: boolean): void {
    if (on === this.on) return;
    this.on = on;
    void this.play(on).catch(() => {});
  }
}
