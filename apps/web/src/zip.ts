const TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();
export function crc32(data: Uint8Array, previous = 0): number {
  let crc = ~previous >>> 0;
  for (let i = 0; i < data.length; i++)
    crc = TABLE[(crc ^ data[i]) & 0xff] ^ (crc >>> 8);
  return ~crc >>> 0;
}

const MAX32 = 0xffffffff;
const MAX16 = 0xffff;
const UTF8_NAMES = 0x0800;

export interface DosTime {
  time: number;
  date: number;
}
export function dosTime(when: Date): DosTime {
  const year = Math.min(2107, Math.max(1980, when.getFullYear()));
  return {
    time:
      (when.getHours() << 11) |
      (when.getMinutes() << 5) |
      Math.floor(when.getSeconds() / 2),
    date: ((year - 1980) << 9) | ((when.getMonth() + 1) << 5) | when.getDate(),
  };
}

class Bytes {
  private parts: number[] = [];
  u16(value: number): this {
    this.parts.push(value & 0xff, (value >>> 8) & 0xff);
    return this;
  }
  u32(value: number): this {
    return this.u16(value & 0xffff).u16(Math.floor(value / 0x10000) & 0xffff);
  }
  u64(value: number): this {
    return this.u32(value % 0x100000000).u32(Math.floor(value / 0x100000000));
  }
  raw(bytes: Uint8Array): this {
    for (const byte of bytes) this.parts.push(byte);
    return this;
  }
  get length(): number {
    return this.parts.length;
  }
  done(): Uint8Array<ArrayBuffer> {
    return new Uint8Array(this.parts);
  }
}

interface Entry {
  name: Uint8Array;
  crc: number;
  size: number;
  offset: number;
  when: DosTime;
}

export class Zip {
  private parts: BlobPart[] = [];
  private entries: Entry[] = [];
  private offset = 0;
  private names = new Set<string>();
  async add(name: string, data: Blob, when: Date = new Date()): Promise<void> {
    if (this.names.has(name)) throw new Error("duplicate_entry");
    this.names.add(name);
    let crc = 0;
    const reader = data.stream().getReader();
    for (;;) {
      const next = await reader.read();
      if (next.done) break;
      crc = crc32(next.value, crc);
    }
    const entry: Entry = {
      name: new TextEncoder().encode(name),
      crc,
      size: data.size,
      offset: this.offset,
      when: dosTime(when),
    };
    const zip64 = entry.size >= MAX32;
    const header = new Bytes()
      .u32(0x04034b50)
      .u16(zip64 ? 45 : 20)
      .u16(UTF8_NAMES)
      .u16(0)
      .u16(entry.when.time)
      .u16(entry.when.date)
      .u32(entry.crc)
      .u32(zip64 ? MAX32 : entry.size)
      .u32(zip64 ? MAX32 : entry.size)
      .u16(entry.name.length)
      .u16(zip64 ? 20 : 0)
      .raw(entry.name);
    if (zip64) header.u16(1).u16(16).u64(entry.size).u64(entry.size);
    this.parts.push(header.done(), data);
    this.offset += header.length + entry.size;
    this.entries.push(entry);
  }
  finish(): Blob {
    const start = this.offset;
    const directory = new Bytes();
    let wide = this.entries.length >= MAX16;
    for (const entry of this.entries) {
      const bigSize = entry.size >= MAX32,
        bigOffset = entry.offset >= MAX32;
      const extra = new Bytes();
      if (bigSize) extra.u64(entry.size).u64(entry.size);
      if (bigOffset) extra.u64(entry.offset);
      const zip64 = bigSize || bigOffset;
      wide ||= zip64;
      directory
        .u32(0x02014b50)
        .u16((3 << 8) | (zip64 ? 45 : 20))
        .u16(zip64 ? 45 : 20)
        .u16(UTF8_NAMES)
        .u16(0)
        .u16(entry.when.time)
        .u16(entry.when.date)
        .u32(entry.crc)
        .u32(bigSize ? MAX32 : entry.size)
        .u32(bigSize ? MAX32 : entry.size)
        .u16(entry.name.length)
        .u16(zip64 ? extra.length + 4 : 0)
        .u16(0)
        .u16(0)
        .u16(0)
        .u32(0o100644 * 0x10000)
        .u32(bigOffset ? MAX32 : entry.offset)
        .raw(entry.name);
      if (zip64) directory.u16(1).u16(extra.length).raw(extra.done());
    }
    const size = directory.length;
    const end = new Bytes();
    wide ||= start >= MAX32 || size >= MAX32;
    if (wide) {
      const record = start + size;
      end
        .u32(0x06064b50)
        .u64(44)
        .u16((3 << 8) | 45)
        .u16(45)
        .u32(0)
        .u32(0)
        .u64(this.entries.length)
        .u64(this.entries.length)
        .u64(size)
        .u64(start)
        .u32(0x07064b50)
        .u32(0)
        .u64(record)
        .u32(1);
    }
    end
      .u32(0x06054b50)
      .u16(0)
      .u16(0)
      .u16(wide ? MAX16 : this.entries.length)
      .u16(wide ? MAX16 : this.entries.length)
      .u32(wide ? MAX32 : size)
      .u32(wide ? MAX32 : start)
      .u16(0);
    return new Blob([...this.parts, directory.done(), end.done()], {
      type: "application/zip",
    });
  }
}
