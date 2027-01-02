import type { HoldAction, HoldControl, HoldState } from '@rocket-vibe/provider-api/calls';
import type { TranslateFn } from '../ui/messages.ts';
import { callShare } from './callShare.ts';
import { teamsTransfer, type ShowTransfer } from './teamsTransfer.ts';

type Voice = {
  snapshot(): { room?: string | null; state: string; sharing?: boolean };
  setCallHeld?(id: string, held: boolean): Promise<boolean>;
};

export type CallHold = { id: string; state: HoldState; press: (action: HoldAction) => void };
export type ShowHold = (hold: CallHold | null) => void;

export function holdActions(state: HoldState, connected: boolean): HoldAction[] {
  switch (state.phase) {
    case 'live': return connected && state.canHold ? ['hold'] : [];
    case 'holding':
    case 'held':
    case 'resumeFailed': return ['resume'];
    case 'resuming': return [];
    case 'holdFailed': return state.canHold ? ['hold', 'back'] : ['back'];
    case 'replaced': return ['back'];
  }
}

export function holdButton(t: TranslateFn, state: HoldState, action: HoldAction): string {
  if (action === 'back') return t('call.backToCall');
  if (state.phase === 'resumeFailed' || state.phase === 'holdFailed') return t('common.retry');
  return action === 'hold' ? t('call.hold') : t('call.resume');
}

export function holdLabel(t: TranslateFn, state: HoldState, name: string, now: number): string | null {
  switch (state.phase) {
    case 'live': return null;
    case 'holding': return t('call.holding');
    case 'held': {
      const seconds = Math.max(0, Math.floor((now - (state.since ?? now)) / 1000));
      const time = Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0');
      return t('call.onHold', { time });
    }
    case 'resuming': return t('call.resuming');
    case 'holdFailed': return name.trim() ? t('call.holdFailed', { name }) : t('call.holdFailedUnknown');
    case 'resumeFailed': return t('call.resumeFailed');
    case 'replaced': return t('call.holdReplaced');
  }
}

export function teamsHold(voice: Voice, id: string, alive: () => boolean, show: ShowHold, showTransfer?: ShowTransfer): HoldControl | undefined {
  if (typeof voice.setCallHeld !== 'function') return undefined;
  const setHeld = voice.setCallHeld.bind(voice);
  const current = () => alive() && voice.snapshot().room === id;
  let listener: ((action: HoldAction) => void) | undefined;
  let latest: HoldState | null = null;
  return {
    transfer: showTransfer && teamsTransfer(id, current, () => voice.snapshot().state === 'connected', showTransfer),
    listen(action) {
      listener = action;
      return () => { if (listener === action) listener = undefined; };
    },
    show(state) {
      if (!current()) return;
      latest = state;
      const send = listener;
      if (!state || !send) return show(null);
      show({ id, state, press(action) {
        if (!current() || send !== listener || latest?.phase !== state.phase) return;
        if (holdActions(latest, voice.snapshot().state === 'connected').includes(action)) send(action);
      } });
    },
    async setHeld(held) {
      if (!current()) return false;
      const sharing = held && voice.snapshot().sharing;
      const confirmed = await setHeld(id, held);
      if (!current() || !confirmed) return false;
      if (sharing) callShare.end({ why: 'localHold' });
      return true;
    },
  };
}
