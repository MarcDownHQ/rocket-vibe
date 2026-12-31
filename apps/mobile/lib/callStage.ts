/** Who is on the stage: someone else's shared screen before one's own, which is a small card beside it. Node-pure. */
export function onStage<Member extends { local: boolean; screen?: boolean }>(members: readonly Member[]): Member | undefined {
  const sharing = members.filter((member) => member.screen === true);
  return sharing.find((member) => !member.local) ?? sharing[0];
}
