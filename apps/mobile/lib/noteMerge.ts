function change(base: string[], next: string[]) {
  let start = 0, same = 0;
  const length = Math.min(base.length, next.length);
  while (start < length && base[start] === next[start]) start++;
  while (same < length - start && base.at(-1 - same) === next.at(-1 - same)) same++;
  return { start, end: base.length - same, text: next.slice(start, next.length - same) };
}

export function mergeNotes(base: string, local: string, remote: string): string | null {
  if (local === remote || base === remote) return local;
  if (local === base) return remote;
  const before = Array.from(base), draft = Array.from(local);
  const mine = change(before, draft), incoming = change(before, Array.from(remote));
  if (mine.start === incoming.start) return null;
  let shift = 0;
  if (mine.end <= incoming.start) shift = draft.length - before.length;
  else if (incoming.end > mine.start) return null;
  return draft.slice(0, incoming.start + shift).concat(incoming.text, draft.slice(incoming.end + shift)).join('');
}

export function notePosition(text: string, offset: number): string {
  const lines = Array.from(text).slice(0, offset).join('').split('\n');
  return lines.length + ':' + (Array.from(lines[lines.length - 1]).length + 1);
}
