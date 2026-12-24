/** The server whose account is on screen, for the background task: that one keeps its own connection. */
let shown: string | null = null;
const listeners = new Set<() => void>();

export function shownAccount(): string | null {
  return shown;
}

export function setShownAccount(baseUrl: string | null): void {
  if (shown === baseUrl) return;
  shown = baseUrl;
  for (const listener of [...listeners]) listener();
}

export function onShownAccountChange(listener: () => void): () => void {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}
