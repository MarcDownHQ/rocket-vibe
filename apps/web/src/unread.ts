/** What a badge reads, as on the desktop: capped, with an "@" for a mention. */
export function badgeText(unread: number, mentions = 0): string {
  return (mentions > 0 ? "@" : "") + (unread > 99 ? "99+" : String(unread));
}
