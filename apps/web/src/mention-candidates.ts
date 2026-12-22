export type MentionUser = {
  id: string;
  username: string;
  display_name: string;
  deleted?: boolean;
};

export const MENTION_LIMIT = 8;

const SPECIAL: MentionUser[] = [
  { id: "all", username: "all", display_name: "" },
  { id: "here", username: "here", display_name: "" },
];

export function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

function rank(query: string, user: MentionUser): number | null {
  const username = fold(user.username),
    name = fold(user.display_name);
  if (!query) return 2;
  if (username === query) return 0;
  if (username.startsWith(query)) return 1;
  if (name.split(/\s+/).some((word) => word.startsWith(query))) return 2;
  if (name.includes(query)) return 3;
  return null;
}

export function mentionCandidates(
  query: string,
  local: readonly MentionUser[],
  remote: readonly MentionUser[],
  me?: string,
  limit = MENTION_LIMIT,
): MentionUser[] {
  const q = fold(query),
    seen = new Set<string>(),
    special: MentionUser[] = [],
    people: { user: MentionUser; rank: number; order: number }[] = [];
  for (const user of SPECIAL)
    if (user.username.startsWith(q)) special.push(user);
  for (const user of [...local, ...remote]) {
    if (user.deleted || user.id === me || seen.has(user.id)) continue;
    seen.add(user.id);
    const r = rank(q, user);
    if (r !== null) people.push({ user, rank: r, order: people.length });
  }
  people.sort((a, b) => a.rank - b.rank || a.order - b.order);
  return [...special, ...people.map((p) => p.user)].slice(0, limit);
}
