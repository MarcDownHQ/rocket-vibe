import type { TransferAction, TransferControl, TransferState } from '@rocket-vibe/provider-api/calls';
import type { TranslateFn } from '../ui/messages.ts';

export type Colleague = { id: string; name: string; detail: string };
export type SearchPeople = (query: string) => Promise<Colleague[]>;
export type CallTransfer = {
  id: string;
  state: TransferState;
  name: string;
  choose: () => void;
  cancel: () => void;
  send: (person: Colleague) => void;
};
export type ShowTransfer = (transfer: CallTransfer | null) => void;

export function transferTargets(people: Colleague[], me: string, peer: string): Colleague[] {
  const seen = new Set([me.toLowerCase(), peer.toLowerCase()]);
  return people.filter(person => {
    const id = person.id.toLowerCase();
    if (seen.has(id) || !/^8:orgid:[a-zA-Z0-9][a-zA-Z0-9-]*$/.test(person.id) || !person.name.trim()) return false;
    seen.add(id);
    return true;
  });
}

export function transferResult(t: TranslateFn, transfer: CallTransfer | null): string | null {
  if (transfer?.state.phase === 'transferred') return t('call.transferred', { name: transfer.name });
  if (transfer?.state.phase === 'unknown') return t('call.transferUnknown', { name: transfer.name });
  return null;
}

export function teamsTransfer(id: string, current: () => boolean, connected: () => boolean, show: ShowTransfer): TransferControl {
  let listener: ((action: TransferAction) => void) | undefined;
  let latest: TransferState | null = null;
  let selected: Colleague | undefined;
  return {
    listen(action) {
      listener = action;
      return () => { if (listener === action) listener = undefined; };
    },
    show(state) {
      if (!current()) return;
      latest = state;
      const act = listener;
      if (!state || !act) return show(null);
      const active = () => current() && listener === act && latest === state;
      const name = 'target' in state && selected?.id === state.target ? selected.name : '';
      show({
        id, state, name,
        choose() {
          if (active() && connected() && (state.phase === 'available' || state.phase === 'failed')) act({ kind: 'choose' });
        },
        cancel() {
          if (active() && (state.phase === 'preparing' || state.phase === 'choosing')) act({ kind: 'cancel' });
        },
        send(person) {
          if (!active() || !connected() || state.phase !== 'choosing') return;
          selected = person;
          act({ kind: 'send', target: person.id });
        },
      });
    },
  };
}
