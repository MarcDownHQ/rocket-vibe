/**
 * Storing a file in a room's folder on OneDrive or SharePoint: never over a
 * file already there, in one request when small, else through an upload
 * session, whose pieces resume where Microsoft says they stopped. Mirrors
 * `crates/rv-teams/src/upload.rs`.
 */

import type { FileToSend, TransportUpload } from '@rocket-vibe/provider-api/uploads';
import { GRAPH, TeamsError } from './auth.ts';
import type { TeamsClient } from './client.ts';

type Doc = Record<string, unknown>;

/** Microsoft asks for a session above 4 MiB. */
const PLAIN_MAX = 4 << 20;
/** A session's pieces are multiples of 320 KiB. */
export const PIECE = 16 * 320 * 1024;
const PIECE_TRIES = 5;
const NAMES = 50;

/** `name` as OneDrive and SharePoint accept it. */
export function storedName(name: string): string {
  // eslint-disable-next-line no-control-regex
  const clean = name.replace(/["*:<>?/\\|\u0000-\u001f\u007f-\u009f]/g, '_').trim().replace(/\.+$/, '').trimEnd().replaceAll('_vti_', '_vti-');
  const stem = (clean.split('.')[0] ?? '').trimEnd();
  const reserved = clean === '' || clean.startsWith('~$') || /^(con|prn|aux|nul|(com|lpt)[0-9])$/i.test(stem) || /^(\.lock|desktop\.ini)$/i.test(clean);
  return reserved ? `_${clean}` : clean;
}

/** `report.pdf`, then `report 1.pdf`, `report 2.pdf`, as Graph's own rename does. */
export function numbered(name: string, n: number): string {
  if (n === 0) return name;
  const dot = name.lastIndexOf('.');
  return dot > 0 ? `${name.slice(0, dot)} ${n}${name.slice(dot)}` : `${name} ${n}`;
}

function parsed(body: string): Doc {
  try {
    const value = JSON.parse(body) as unknown;
    return typeof value === 'object' && value !== null ? (value as Doc) : {};
  } catch {
    return {};
  }
}

/** Where Microsoft wants the next piece to start. */
function nextStart(body: Doc): number | null {
  const range = Array.isArray(body.nextExpectedRanges) ? (body.nextExpectedRanges as unknown[])[0] : null;
  const start = typeof range === 'string' ? Number.parseInt(range, 10) : NaN;
  return Number.isSafeInteger(start) ? start : null;
}

function itemId(body: Doc, status: number): string {
  if (typeof body.id !== 'string' || body.id === '') throw new TeamsError('teams_upload_no_id', status);
  return body.id;
}

export type Upload = {
  client: TeamsClient;
  transport: TransportUpload;
  rid: string;
  file: FileToSend;
  size: number | null;
  progress: (fraction: number) => void;
  cancelable: (cancel: () => Promise<void>) => void;
  cancelled: () => boolean;
  pause: (ms: number) => Promise<void>;
};

async function put(upload: Upload, url: string, headers: Record<string, string>, part?: { start: number; end: number }): Promise<{ status: number; body: Doc }> {
  if (upload.cancelled()) throw new TeamsError('cancelled');
  const size = part?.end === undefined ? 1 : part.end - part.start;
  const result = await upload.transport(
    url, headers, { ...upload.file, ...(part ? { part } : {}) },
    (fraction) => upload.progress(part && upload.size ? (part.start + fraction * size) / upload.size : fraction),
    upload.cancelable,
  ).catch((e: unknown) => {
    if (e instanceof Error && 'status' in e && e.status === 0) return { status: 0, body: '' };
    throw e;
  });
  if (upload.cancelled()) throw new TeamsError('cancelled');
  return { status: result.status, body: parsed(result.body) };
}

const refusal = (status: number) => (status === 0 ? new TeamsError('connection_failed') : new TeamsError('upload_failed', status));

/** Stores the file as a new one of the room's folder; answers its item id. */
export async function storeFile(upload: Upload): Promise<string> {
  const { client, rid } = upload;
  const name = storedName(upload.file.name);
  if (upload.size !== null && upload.size > PLAIN_MAX) return storeInPieces(upload, name, upload.size);
  const url = await client.contentUrl(rid, name);
  for (let again = false; ; again = true) {
    const bearer = await client.tokens.graph();
    const { status, body } = await put(upload, url, { authorization: `Bearer ${bearer}` });
    if (status === 401 && !again) {
      client.tokens.forget(GRAPH, bearer);
      continue;
    }
    if (status < 200 || status >= 300) throw refusal(status);
    return itemId(body, status);
  }
}

/** A session's own `rename` is reported ignored, so the free name is found
 *  here and asked for with `fail`: whichever step meets a taken name, the next
 *  one is tried. */
async function storeInPieces(upload: Upload, name: string, size: number): Promise<string> {
  for (let n = 0; n < NAMES; n++) {
    const free = numbered(name, n);
    if (await upload.client.fileNamed(upload.rid, free)) continue;
    try {
      return await storeNamed(upload, free, size);
    } catch (e) {
      if (!(e instanceof TeamsError) || e.status !== 409) throw e;
    }
  }
  throw refusal(409);
}

async function storeNamed(upload: Upload, name: string, size: number): Promise<string> {
  const target = await upload.client.uploadSession(upload.rid, name);
  let start = 0;
  for (let failed = 0; ;) {
    const end = Math.min(start + PIECE, size);
    try {
      const { status, body } = await put(upload, target, { 'content-range': `bytes ${start}-${end - 1}/${size}` }, { start, end });
      if (status === 200 || status === 201) return itemId(body, status);
      if (status !== 202) throw refusal(status);
      const next = nextStart(body) ?? end;
      if (next <= start || next >= size) throw new TeamsError('teams_upload_no_id', status);
      start = next;
      failed = 0;
    } catch (e) {
      const passing = e instanceof TeamsError && (e.code === 'connection_failed' || e.passing);
      if (!passing || failed === PIECE_TRIES) {
        await upload.client.sessionCall(target, 'DELETE').catch(() => {});
        throw e;
      }
      await upload.pause(2 ** failed * 1000);
      failed += 1;
      const at = await upload.client.sessionCall(target, 'GET').then(nextStart, () => null);
      if (at !== null && at < size) start = at;
    }
  }
}
