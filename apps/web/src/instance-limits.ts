export const MIB = 1024 ** 2;
export const GIB = 1024 ** 3;
export const UPLOAD_QUOTA_MAX_BYTES = 50 * GIB;
export const EMAILS_PER_MINUTE_MAX = 10_000;

export function quotaUnits(bytes: number): { count: number; gib: boolean } {
  return bytes > 0 && bytes % GIB === 0
    ? { count: bytes / GIB, gib: true }
    : { count: Math.ceil(bytes / MIB), gib: false };
}

export function quotaBytes(text: string, gib: boolean): string | undefined {
  const value = text.trim();
  if (!/^\d{1,6}$/.test(value)) return;
  const bytes = Number(value) * (gib ? GIB : MIB);
  return bytes <= UPLOAD_QUOTA_MAX_BYTES ? String(bytes) : undefined;
}

export function emailsPerMinute(text: string): number | undefined {
  const value = text.trim();
  if (!/^\d{1,5}$/.test(value)) return;
  const count = Number(value);
  return count >= 1 && count <= EMAILS_PER_MINUTE_MAX ? count : undefined;
}
