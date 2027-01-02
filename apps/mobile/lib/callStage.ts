import { shareOf } from './callShare.ts';

/** Who is on the stage: someone else's shared screen before one's own, which is a small card beside it. Node-pure. */
export function onStage<Member extends { local: boolean; screen?: boolean }>(members: readonly Member[]): Member | undefined {
  const sharing = members.filter((member) => member.screen === true);
  return sharing.find((member) => !member.local) ?? sharing[0];
}

type ShareState = Pick<import('../modules/voice/index.ts').VoiceSnapshot, 'room' | 'state' | 'sharing' | 'participants'>;

export function livePreview(snapshot: ShareState & { pictured?: boolean }, taken: boolean): string | undefined {
  if (snapshot.state !== 'connected' || shareOf(snapshot, taken) !== 'on') return undefined;
  return snapshot.participants.find((p) => p.local && p.screen)?.identity;
}

export function screenPresenter(snapshot: ShareState): string | undefined {
  return snapshot.participants.find((p) => !p.local && p.screen)?.identity;
}

export function canStartShare(current: ShareState, room: ShareState['room'], presenter: string | undefined): boolean {
  return !!room && current.room === room && current.state === 'connected' && !current.sharing && screenPresenter(current) === presenter;
}
