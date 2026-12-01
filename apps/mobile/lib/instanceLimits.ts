/**
 * Vibez's instance limits as an administrator edits them: an upload quota
 * per account in whole MiB or GiB (bytes on the wire, at most the server's
 * 50 GiB store) and the instance's e-mails per minute.
 */
export const MIB = 1024 ** 2;
export const GIB = 1024 ** 3;
export const UPLOAD_QUOTA_MAX_BYTES = 50 * GIB;
export const EMAILS_PER_MINUTE_MAX = 10_000;

export type InstanceLimits = { uploadQuotaBytes: number | null; emailsPerMinute: number | null };
export type InstanceLimitsChange = { uploadQuotaBytes?: number; emailsPerMinute?: number };

export function quotaUnits(bytes: number): { count: number; gib: boolean } {
  return bytes > 0 && bytes % GIB === 0 ? { count: bytes / GIB, gib: true } : { count: Math.ceil(bytes / MIB), gib: false };
}

export function quotaBytes(text: string, gib: boolean): number | null {
  const value = text.trim();
  if (!/^\d{1,6}$/.test(value)) return null;
  const bytes = Number(value) * (gib ? GIB : MIB);
  return bytes <= UPLOAD_QUOTA_MAX_BYTES ? bytes : null;
}

export function emailsPerMinute(text: string): number | null {
  const value = text.trim();
  if (!/^\d{1,5}$/.test(value)) return null;
  const count = Number(value);
  return count >= 1 && count <= EMAILS_PER_MINUTE_MAX ? count : null;
}
