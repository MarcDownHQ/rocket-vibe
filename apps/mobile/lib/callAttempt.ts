import { CALL_LEFT } from '@rocket-vibe/provider-api/calls';

type Voice = { snapshot(): { room?: string | null }; disconnect(): Promise<void> };

/**
 * One go at a call from its screen, until the screen closes: the voice session
 * is opened through it, so that a call still being placed, joined or answered
 * then neither opens one nor keeps the one it has. Node-pure.
 */
export class CallAttempt {
  private readonly voice: Voice | null;
  private readonly callId: string;
  private closed = false;

  constructor(voice: Voice | null, callId: string) {
    this.voice = voice;
    this.callId = callId;
  }

  /** The screen is still there. */
  get alive(): boolean {
    return !this.closed;
  }

  /** Opens a voice session: false when the engine cannot; refused once the screen closed. */
  async open(connect: () => Promise<boolean>, replacing?: string): Promise<boolean> {
    this.check();
    if (replacing !== undefined && this.voice?.snapshot().room !== replacing) return false;
    const opened = await connect();
    if (this.closed) await this.hangUp();
    this.check();
    return opened;
  }

  async answerWaiting(answer: () => Promise<void>): Promise<void> {
    this.check();
    try {
      await answer();
    } catch (failure) {
      this.leave();
      throw failure;
    }
  }

  /** What `work` gives, unless the screen closed meanwhile. */
  async during<T>(work: Promise<T>): Promise<T> {
    const done = await work;
    this.check();
    return done;
  }

  /** The screen closes: its voice session ends at once, another call's is left alone. */
  leave(): void {
    if (this.closed) return;
    this.closed = true;
    void this.hangUp();
  }

  private check(): void {
    if (this.closed) throw new Error(CALL_LEFT);
  }

  private async hangUp(): Promise<void> {
    if (this.voice?.snapshot().room === this.callId) await this.voice.disconnect().catch(() => {});
  }
}
