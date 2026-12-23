/**
 * What Trouter pushes: JSON, or JSON gzipped then base64. React Native has no
 * inflater to call, and these bodies are a few kilobytes.
 */

type Doc = Record<string, unknown>;

const LIMIT = 1 << 20;
const LENGTHS = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_BITS = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DISTANCES = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const CODE_ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

type Huffman = { counts: number[]; symbols: number[] };

function huffman(lengths: readonly number[]): Huffman {
  const counts = new Array<number>(16).fill(0);
  for (const length of lengths) counts[length]!++;
  counts[0] = 0;
  const symbols: number[] = [];
  for (let length = 1; length < 16; length++) lengths.forEach((l, symbol) => { if (l === length) symbols.push(symbol); });
  return { counts, symbols };
}

const FIXED_LENGTHS = huffman([...Array<number>(144).fill(8), ...Array<number>(112).fill(9), ...Array<number>(24).fill(7), ...Array<number>(8).fill(8)]);
const FIXED_DISTANCES = huffman(Array<number>(30).fill(5));

function inflate(bytes: Uint8Array, start: number): Uint8Array {
  const out: number[] = [];
  let at = start, held = 0, holding = 0;
  const bits = (n: number): number => {
    while (holding < n) {
      if (at >= bytes.length) throw new RangeError('cut');
      held |= bytes[at++]! << holding;
      holding += 8;
    }
    const value = held & ((1 << n) - 1);
    held >>>= n;
    holding -= n;
    return value;
  };
  const symbol = ({ counts, symbols }: Huffman): number => {
    let code = 0, first = 0, index = 0;
    for (let length = 1; length < 16; length++) {
      code |= bits(1);
      const count = counts[length]!;
      if (code - count < first) return symbols[index + code - first]!;
      index += count;
      first = (first + count) << 1;
      code <<= 1;
    }
    throw new RangeError('code');
  };
  const compressed = (lengths: Huffman, distances: Huffman): void => {
    for (;;) {
      const read = symbol(lengths);
      if (read === 256) return;
      if (read < 256) {
        out.push(read);
      } else {
        const length = (LENGTHS[read - 257] ?? NaN) + bits(LENGTH_BITS[read - 257] ?? 0);
        const code = symbol(distances);
        const distance = (DISTANCES[code] ?? NaN) + bits(Math.max(0, (code >> 1) - 1));
        if (!(length > 0) || !(distance <= out.length)) throw new RangeError('distance');
        for (let n = 0; n < length; n++) out.push(out[out.length - distance]!);
      }
      if (out.length > LIMIT) throw new RangeError('size');
    }
  };
  for (let last = false; !last;) {
    last = bits(1) === 1;
    const kind = bits(2);
    if (kind === 0) {
      held = holding = 0;
      const length = bytes[at]! | (bytes[at + 1]! << 8);
      at += 4;
      if (at + length > bytes.length || out.length + length > LIMIT) throw new RangeError('stored');
      for (let n = 0; n < length; n++) out.push(bytes[at++]!);
    } else if (kind === 1) {
      compressed(FIXED_LENGTHS, FIXED_DISTANCES);
    } else if (kind === 2) {
      const literals = bits(5) + 257, distances = bits(5) + 1, codes = bits(4) + 4;
      const order = new Array<number>(19).fill(0);
      for (let n = 0; n < codes; n++) order[CODE_ORDER[n]!] = bits(3);
      const table = huffman(order);
      const lengths: number[] = [];
      while (lengths.length < literals + distances) {
        const read = symbol(table);
        if (read < 16) lengths.push(read);
        else {
          const repeated = read === 16 ? lengths[lengths.length - 1] : 0;
          if (repeated === undefined) throw new RangeError('repeat');
          const times = read === 16 ? 3 + bits(2) : read === 17 ? 3 + bits(3) : 11 + bits(7);
          for (let n = 0; n < times; n++) lengths.push(repeated);
        }
      }
      compressed(huffman(lengths.slice(0, literals)), huffman(lengths.slice(literals, literals + distances)));
    } else {
      throw new RangeError('block');
    }
  }
  return Uint8Array.from(out);
}

/** The bytes a gzip holds; null when it is not one, is cut or is over 1 MiB. */
export function gunzip(bytes: Uint8Array): Uint8Array | null {
  if (bytes[0] !== 0x1f || bytes[1] !== 0x8b || bytes[2] !== 8) return null;
  const flags = bytes[3]!;
  let at = 10;
  if (flags & 4) at += 2 + (bytes[at]! | (bytes[at + 1]! << 8));
  for (const flag of [8, 16]) if (flags & flag) { while (at < bytes.length && bytes[at] !== 0) at++; at++; }
  if (flags & 2) at += 2;
  try { return inflate(bytes, at); } catch { return null; }
}

function unbase64(raw: string): Uint8Array {
  const standard = raw.trim().replace(/-/g, '+').replace(/_/g, '/').replace(/=+$/, '');
  return Uint8Array.from(globalThis.atob(standard + '='.repeat((4 - (standard.length % 4)) % 4)), (ch) => ch.charCodeAt(0));
}

/** The JSON object in a base64 text, gzipped or not. */
export function jsonOfBase64(raw: string): Doc | null {
  try {
    const bytes = unbase64(raw);
    const plain = gunzip(bytes) ?? bytes;
    const parsed = JSON.parse(decodeURIComponent(Array.from(plain, (b) => `%${b.toString(16).padStart(2, '0')}`).join(''))) as unknown;
    return typeof parsed === 'object' && parsed !== null ? (parsed as Doc) : null;
  } catch {
    return null;
  }
}

/** A header of a pushed request, whatever its case. */
export function pushedHeader(envelope: Doc, name: string): string | null {
  const headers = (envelope.headers ?? {}) as Doc;
  const key = Object.keys(headers).find((k) => k.toLowerCase() === name.toLowerCase());
  const value = key === undefined ? undefined : headers[key];
  return typeof value === 'string' ? value : null;
}

/** What a pushed request carries, unzipped when its header or first bytes say so. */
export function pushedBody(envelope: Doc): Doc | null {
  let body = envelope.body;
  if (typeof body === 'string') {
    const zipped = pushedHeader(envelope, 'X-Microsoft-Skype-Content-Encoding')?.toLowerCase() === 'gzip' || body.startsWith('H4sI');
    const read = zipped ? jsonOfBase64(body) : null;
    if (read) return read;
    try { body = JSON.parse(body) as unknown; } catch { return null; }
  }
  return typeof body === 'object' && body !== null ? (body as Doc) : null;
}
