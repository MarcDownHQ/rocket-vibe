import type { Room } from "./protocol";
/** The room's own messages only: a thread's replies count in the thread list. */
export function roomUnread(room: Room): number {
  return Number(room.read_state?.unread_roots || 0);
}
export function roomMentions(room: Room): number {
  return (
    Number(room.read_state?.mentions || 0) +
    Number(room.read_state?.group_mentions || 0)
  );
}
/** What a badge reads, as on the desktop: capped, with an "@" for a mention. */
export function badgeText(unread: number, mentions = 0): string {
  return (mentions > 0 ? "@" : "") + (unread > 99 ? "99+" : String(unread));
}
