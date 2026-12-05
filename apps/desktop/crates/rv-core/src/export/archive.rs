//! A zip written in one pass over a seekable file: entries stored or
//! deflated, their header sizes patched once known, ZIP64 past the classic
//! format's limits, names in UTF-8.

use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};

use flate2::Crc;
use flate2::write::DeflateEncoder;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const END64: u32 = 0x0606_4b50;
const LOCATOR64: u32 = 0x0706_4b50;
const UTF8_NAMES: u16 = 0x0800;
const MAX32: u64 = 0xFFFF_FFFF;
const MAX16: u64 = 0xFFFF;

struct Entry {
    name: Vec<u8>,
    deflated: bool,
    time: u16,
    date: u16,
    crc: u32,
    compressed: u64,
    size: u64,
    offset: u64,
}

pub struct Zip {
    out: BufWriter<File>,
    at: u64,
    entries: Vec<Entry>,
}

struct Counted<W: Write> {
    inner: W,
    written: u64,
}

impl<W: Write> Write for Counted<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn dos(at: chrono::NaiveDateTime) -> (u16, u16) {
    use chrono::{Datelike as _, Timelike as _};
    if at.year() < 1980 {
        return (0, (1 << 5) | 1);
    }
    let year = (at.year() - 1980).min(127) as u16;
    (
        ((at.hour() as u16) << 11) | ((at.minute() as u16) << 5) | (at.second() as u16 / 2),
        (year << 9) | ((at.month() as u16) << 5) | at.day() as u16,
    )
}

fn version(zip64: bool, deflated: bool) -> u16 {
    if zip64 {
        45
    } else if deflated {
        20
    } else {
        10
    }
}

impl Zip {
    pub fn new(file: File) -> Self {
        Zip { out: BufWriter::new(file), at: 0, entries: Vec::new() }
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.out.write_all(bytes)?;
        self.at += bytes.len() as u64;
        Ok(())
    }

    /// Adds `source` under `name`, `size` bytes long, deflated when asked.
    pub fn add(
        &mut self,
        name: &str,
        source: &mut impl Read,
        size: u64,
        deflate: bool,
        at: chrono::NaiveDateTime,
    ) -> io::Result<()> {
        let (time, date) = dos(at);
        let offset = self.at;
        let zip64 = size >= MAX32 - (MAX32 >> 4);
        let mut header = Vec::with_capacity(64 + name.len());
        header.extend(LOCAL.to_le_bytes());
        header.extend(version(zip64, deflate).to_le_bytes());
        header.extend(UTF8_NAMES.to_le_bytes());
        header.extend((if deflate { 8_u16 } else { 0 }).to_le_bytes());
        header.extend(time.to_le_bytes());
        header.extend(date.to_le_bytes());
        header.extend([0; 4]);
        if zip64 {
            header.extend([0xFF; 8]);
        } else {
            header.extend([0; 8]);
        }
        header.extend((name.len() as u16).to_le_bytes());
        header.extend((if zip64 { 20_u16 } else { 0 }).to_le_bytes());
        header.extend(name.as_bytes());
        if zip64 {
            header.extend(1_u16.to_le_bytes());
            header.extend(16_u16.to_le_bytes());
            header.extend([0; 16]);
        }
        self.put(&header)?;
        let mut crc = Crc::new();
        let mut buf = vec![0; 64 * 1024];
        let mut read = 0_u64;
        let compressed = if deflate {
            let mut encoder =
                DeflateEncoder::new(Counted { inner: &mut self.out, written: 0 }, flate2::Compression::default());
            loop {
                let n = source.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                crc.update(&buf[..n]);
                read += n as u64;
                encoder.write_all(&buf[..n])?;
            }
            encoder.finish()?.written
        } else {
            loop {
                let n = source.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                crc.update(&buf[..n]);
                read += n as u64;
                self.out.write_all(&buf[..n])?;
            }
            read
        };
        if read != size || (!zip64 && compressed >= MAX32) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "entry changed while written"));
        }
        self.at += compressed;
        self.out.flush()?;
        let mut file = self.out.get_mut().try_clone()?;
        file.seek(SeekFrom::Start(offset + 14))?;
        file.write_all(&crc.sum().to_le_bytes())?;
        if zip64 {
            file.seek(SeekFrom::Start(offset + 30 + name.len() as u64 + 4))?;
            file.write_all(&read.to_le_bytes())?;
            file.write_all(&compressed.to_le_bytes())?;
        } else {
            file.write_all(&(compressed as u32).to_le_bytes())?;
            file.write_all(&(read as u32).to_le_bytes())?;
        }
        file.seek(SeekFrom::Start(self.at))?;
        self.entries.push(Entry {
            name: name.as_bytes().to_vec(),
            deflated: deflate,
            time,
            date,
            crc: crc.sum(),
            compressed,
            size: read,
            offset,
        });
        Ok(())
    }

    /// The central directory, then the file, flushed.
    pub fn finish(mut self) -> io::Result<File> {
        let start = self.at;
        for i in 0..self.entries.len() {
            let e = &self.entries[i];
            let mut extra = Vec::new();
            let clamp = |value: u64, extra: &mut Vec<u8>| {
                if value >= MAX32 {
                    extra.extend(value.to_le_bytes());
                    u32::MAX
                } else {
                    value as u32
                }
            };
            let size = clamp(e.size, &mut extra);
            let compressed = clamp(e.compressed, &mut extra);
            let offset = clamp(e.offset, &mut extra);
            let zip64 = !extra.is_empty();
            let mut record = Vec::with_capacity(64 + e.name.len());
            record.extend(CENTRAL.to_le_bytes());
            record.extend((0x0300 | version(zip64, e.deflated)).to_le_bytes());
            record.extend(version(zip64, e.deflated).to_le_bytes());
            record.extend(UTF8_NAMES.to_le_bytes());
            record.extend((if e.deflated { 8_u16 } else { 0 }).to_le_bytes());
            record.extend(e.time.to_le_bytes());
            record.extend(e.date.to_le_bytes());
            record.extend(e.crc.to_le_bytes());
            record.extend(compressed.to_le_bytes());
            record.extend(size.to_le_bytes());
            record.extend((e.name.len() as u16).to_le_bytes());
            record.extend((if zip64 { extra.len() as u16 + 4 } else { 0 }).to_le_bytes());
            record.extend([0; 4]);
            record.extend([0; 2]);
            record.extend((0o100644_u32 << 16).to_le_bytes());
            record.extend(offset.to_le_bytes());
            record.extend(&e.name);
            if zip64 {
                record.extend(1_u16.to_le_bytes());
                record.extend((extra.len() as u16).to_le_bytes());
                record.extend(&extra);
            }
            self.put(&record)?;
        }
        let size = self.at - start;
        let count = self.entries.len() as u64;
        if count >= MAX16 || size >= MAX32 || start >= MAX32 {
            let end64 = self.at;
            let mut record = Vec::with_capacity(76);
            record.extend(END64.to_le_bytes());
            record.extend(44_u64.to_le_bytes());
            record.extend((0x0300_u16 | 45).to_le_bytes());
            record.extend(45_u16.to_le_bytes());
            record.extend([0; 8]);
            record.extend(count.to_le_bytes());
            record.extend(count.to_le_bytes());
            record.extend(size.to_le_bytes());
            record.extend(start.to_le_bytes());
            record.extend(LOCATOR64.to_le_bytes());
            record.extend(0_u32.to_le_bytes());
            record.extend(end64.to_le_bytes());
            record.extend(1_u32.to_le_bytes());
            self.put(&record)?;
        }
        let mut end = Vec::with_capacity(22);
        end.extend(END.to_le_bytes());
        end.extend([0; 4]);
        end.extend((count.min(MAX16) as u16).to_le_bytes());
        end.extend((count.min(MAX16) as u16).to_le_bytes());
        end.extend((size.min(MAX32) as u32).to_le_bytes());
        end.extend((start.min(MAX32) as u32).to_le_bytes());
        end.extend([0; 2]);
        self.put(&end)?;
        self.out.flush()?;
        self.out.into_inner().map_err(|e| e.into_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 5).unwrap().and_hms_opt(14, 3, 0).unwrap()
    }

    fn u16_at(b: &[u8], i: usize) -> u16 {
        u16::from_le_bytes([b[i], b[i + 1]])
    }

    fn u32_at(b: &[u8], i: usize) -> u32 {
        u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
    }

    #[test]
    fn entries_read_back_with_their_sizes_and_checksums() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        let mut zip = Zip::new(File::create(&path).unwrap());
        let text = "05/12/2026, 14:03 - Alice: Hello\n".repeat(50);
        zip.add("chat é.txt", &mut text.as_bytes(), text.len() as u64, true, at()).unwrap();
        let photo = [7_u8; 300];
        zip.add("IMG-20261205-WA0001.jpg", &mut &photo[..], 300, false, at()).unwrap();
        zip.finish().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(u32_at(&bytes, 0), LOCAL);
        assert_eq!(u16_at(&bytes, 8), 8, "the text is deflated");
        let compressed = u32_at(&bytes, 18) as usize;
        assert_eq!(u32_at(&bytes, 22) as usize, text.len());
        let mut crc = Crc::new();
        crc.update(text.as_bytes());
        assert_eq!(u32_at(&bytes, 14), crc.sum());
        let name_len = u16_at(&bytes, 26) as usize;
        let data = 30 + name_len;
        let mut inflated = String::new();
        flate2::read::DeflateDecoder::new(&bytes[data..data + compressed]).read_to_string(&mut inflated).unwrap();
        assert_eq!(inflated, text);
        let second = data + compressed;
        assert_eq!(u32_at(&bytes, second), LOCAL);
        assert_eq!(u16_at(&bytes, second + 8), 0, "media is stored");
        assert_eq!(u32_at(&bytes, second + 18), 300);
        let end = bytes.len() - 22;
        assert_eq!(u32_at(&bytes, end), END);
        assert_eq!(u16_at(&bytes, end + 10), 2);
        let directory = u32_at(&bytes, end + 16) as usize;
        assert_eq!(u32_at(&bytes, directory), CENTRAL);
        assert_eq!(u32_at(&bytes, directory + 20) as usize, compressed);
    }

    #[test]
    fn a_source_shorter_than_announced_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut zip = Zip::new(File::create(dir.path().join("b.zip")).unwrap());
        assert!(zip.add("x", &mut &b"abc"[..], 10, false, at()).is_err());
    }
}
