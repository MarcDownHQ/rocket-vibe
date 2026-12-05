//! A zip written in one pass: files stored or deflated, ZIP64 past the classic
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
const ZIP64_FROM: u64 = 0xFFFF_0000;

/// A date and time as zip headers carry them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DosTime {
    pub time: u16,
    pub date: u16,
}

impl DosTime {
    pub fn from(at: chrono::NaiveDateTime) -> Self {
        use chrono::{Datelike as _, Timelike as _};
        if at.year() < 1980 {
            return Self {
                time: 0,
                date: (1 << 5) | 1,
            };
        }
        let year = (at.year() - 1980).min(127) as u16;
        Self {
            time: ((at.hour() as u16) << 11)
                | ((at.minute() as u16) << 5)
                | (at.second() as u16 / 2),
            date: (year << 9) | ((at.month() as u16) << 5) | at.day() as u16,
        }
    }
}

struct Entry {
    name: Vec<u8>,
    deflated: bool,
    when: DosTime,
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

struct Counted<'a, W: Write> {
    inner: &'a mut W,
    written: u64,
}

impl<W: Write> Write for Counted<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn too_large() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "entry too large for its header")
}

impl Zip {
    pub fn new(file: File) -> Self {
        Self {
            out: BufWriter::new(file),
            at: 0,
            entries: Vec::new(),
        }
    }

    /// Adds `source` under `name`; `size` is its length, known or close to it,
    /// which decides whether the entry needs ZIP64.
    pub fn add(
        &mut self,
        name: &str,
        source: &mut impl Read,
        size: u64,
        deflate: bool,
        when: DosTime,
    ) -> io::Result<()> {
        let offset = self.at;
        let zip64 = size >= ZIP64_FROM;
        let name_bytes = name.as_bytes().to_vec();
        let mut header = Vec::with_capacity(30 + name_bytes.len() + 20);
        header.extend_from_slice(&LOCAL.to_le_bytes());
        header.extend_from_slice(&version_needed(zip64, deflate).to_le_bytes());
        header.extend_from_slice(&UTF8_NAMES.to_le_bytes());
        header.extend_from_slice(&method(deflate).to_le_bytes());
        header.extend_from_slice(&when.time.to_le_bytes());
        header.extend_from_slice(&when.date.to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        let placeholder = if zip64 { u32::MAX } else { 0 };
        header.extend_from_slice(&placeholder.to_le_bytes());
        header.extend_from_slice(&placeholder.to_le_bytes());
        header.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        header.extend_from_slice(&(if zip64 { 20u16 } else { 0 }).to_le_bytes());
        header.extend_from_slice(&name_bytes);
        if zip64 {
            header.extend_from_slice(&1u16.to_le_bytes());
            header.extend_from_slice(&16u16.to_le_bytes());
            header.extend_from_slice(&[0; 16]);
        }
        self.out.write_all(&header)?;
        let mut crc = Crc::new();
        let mut buf = vec![0u8; 64 << 10];
        let mut read = 0u64;
        let compressed = {
            let mut counted = Counted {
                inner: &mut self.out,
                written: 0,
            };
            if deflate {
                let mut encoder = DeflateEncoder::new(&mut counted, flate2::Compression::default());
                loop {
                    let n = source.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    crc.update(&buf[..n]);
                    read += n as u64;
                    encoder.write_all(&buf[..n])?;
                }
                encoder.finish()?;
            } else {
                loop {
                    let n = source.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    crc.update(&buf[..n]);
                    read += n as u64;
                    counted.write_all(&buf[..n])?;
                }
            }
            counted.written
        };
        if !zip64 && (read >= MAX32 || compressed >= MAX32) {
            return Err(too_large());
        }
        let end = offset + header.len() as u64 + compressed;
        self.out.seek(SeekFrom::Start(offset + 14))?;
        self.out.write_all(&crc.sum().to_le_bytes())?;
        if zip64 {
            self.out
                .seek(SeekFrom::Start(offset + 30 + name_bytes.len() as u64 + 4))?;
            self.out.write_all(&read.to_le_bytes())?;
            self.out.write_all(&compressed.to_le_bytes())?;
        } else {
            self.out.write_all(&(compressed as u32).to_le_bytes())?;
            self.out.write_all(&(read as u32).to_le_bytes())?;
        }
        self.out.seek(SeekFrom::Start(end))?;
        self.at = end;
        self.entries.push(Entry {
            name: name_bytes,
            deflated: deflate,
            when,
            crc: crc.sum(),
            compressed,
            size: read,
            offset,
        });
        Ok(())
    }

    /// Writes the central directory and hands the file back, synced.
    pub fn finish(mut self) -> io::Result<File> {
        let start = self.at;
        let mut directory = Vec::new();
        for e in &self.entries {
            let mut extra = Vec::new();
            let size32 = clamp(e.size, &mut extra);
            let compressed32 = clamp(e.compressed, &mut extra);
            let offset32 = clamp(e.offset, &mut extra);
            let zip64 = !extra.is_empty();
            directory.extend_from_slice(&CENTRAL.to_le_bytes());
            directory.extend_from_slice(&45u16.to_le_bytes());
            directory.extend_from_slice(&version_needed(zip64, e.deflated).to_le_bytes());
            directory.extend_from_slice(&UTF8_NAMES.to_le_bytes());
            directory.extend_from_slice(&method(e.deflated).to_le_bytes());
            directory.extend_from_slice(&e.when.time.to_le_bytes());
            directory.extend_from_slice(&e.when.date.to_le_bytes());
            directory.extend_from_slice(&e.crc.to_le_bytes());
            directory.extend_from_slice(&compressed32.to_le_bytes());
            directory.extend_from_slice(&size32.to_le_bytes());
            directory.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
            let extra_len = if zip64 { extra.len() as u16 + 4 } else { 0 };
            directory.extend_from_slice(&extra_len.to_le_bytes());
            directory.extend_from_slice(&[0; 6]);
            directory.extend_from_slice(&0u32.to_le_bytes());
            directory.extend_from_slice(&offset32.to_le_bytes());
            directory.extend_from_slice(&e.name);
            if zip64 {
                directory.extend_from_slice(&1u16.to_le_bytes());
                directory.extend_from_slice(&(extra.len() as u16).to_le_bytes());
                directory.extend_from_slice(&extra);
            }
        }
        self.out.write_all(&directory)?;
        let size = directory.len() as u64;
        let count = self.entries.len() as u64;
        let mut end = Vec::new();
        if count >= 0xFFFF || start >= MAX32 || size >= MAX32 {
            let record = start + size;
            end.extend_from_slice(&END64.to_le_bytes());
            end.extend_from_slice(&44u64.to_le_bytes());
            end.extend_from_slice(&45u16.to_le_bytes());
            end.extend_from_slice(&45u16.to_le_bytes());
            end.extend_from_slice(&[0; 8]);
            end.extend_from_slice(&count.to_le_bytes());
            end.extend_from_slice(&count.to_le_bytes());
            end.extend_from_slice(&size.to_le_bytes());
            end.extend_from_slice(&start.to_le_bytes());
            end.extend_from_slice(&LOCATOR64.to_le_bytes());
            end.extend_from_slice(&0u32.to_le_bytes());
            end.extend_from_slice(&record.to_le_bytes());
            end.extend_from_slice(&1u32.to_le_bytes());
        }
        end.extend_from_slice(&END.to_le_bytes());
        end.extend_from_slice(&[0; 4]);
        let count16 = count.min(0xFFFF) as u16;
        end.extend_from_slice(&count16.to_le_bytes());
        end.extend_from_slice(&count16.to_le_bytes());
        end.extend_from_slice(&clamp(size, &mut Vec::new()).to_le_bytes());
        end.extend_from_slice(&clamp(start, &mut Vec::new()).to_le_bytes());
        end.extend_from_slice(&0u16.to_le_bytes());
        self.out.write_all(&end)?;
        let file = self.out.into_inner().map_err(|e| e.into_error())?;
        file.sync_all()?;
        Ok(file)
    }
}

fn clamp(value: u64, extra: &mut Vec<u8>) -> u32 {
    if value >= MAX32 {
        extra.extend_from_slice(&value.to_le_bytes());
        u32::MAX
    } else {
        value as u32
    }
}

fn version_needed(zip64: bool, deflate: bool) -> u16 {
    match (zip64, deflate) {
        (true, _) => 45,
        (false, true) => 20,
        (false, false) => 10,
    }
}

fn method(deflate: bool) -> u16 {
    if deflate { 8 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_at(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([b[at], b[at + 1]])
    }

    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn entries_read_back_through_the_central_directory() {
        let dir = std::env::temp_dir().join(format!("rv-zip-test-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.zip");
        let text = "05/12/2026, 14:03 - Alice: Hello\n".repeat(200);
        let photo: Vec<u8> = (0..5000u32).map(|i| (i * 7) as u8).collect();
        let when = DosTime::from(
            chrono::NaiveDate::from_ymd_opt(2026, 12, 5)
                .unwrap()
                .and_hms_opt(14, 3, 30)
                .unwrap(),
        );
        let mut zip = Zip::new(File::create(&path).unwrap());
        zip.add(
            "IMG-20261205-WA0001.jpg",
            &mut photo.as_slice(),
            photo.len() as u64,
            false,
            when,
        )
        .unwrap();
        zip.add(
            "WhatsApp Chat with Équipe.txt",
            &mut text.as_bytes(),
            text.len() as u64,
            true,
            when,
        )
        .unwrap();
        zip.finish().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let end = bytes.len() - 22;
        assert_eq!(u32_at(&bytes, end), END);
        assert_eq!(u16_at(&bytes, end + 10), 2);
        let mut at = u32_at(&bytes, end + 16) as usize;
        let mut found = Vec::new();
        for _ in 0..2 {
            assert_eq!(u32_at(&bytes, at), CENTRAL);
            assert_eq!(u16_at(&bytes, at + 8) & UTF8_NAMES, UTF8_NAMES);
            let deflated = u16_at(&bytes, at + 10) == 8;
            assert_eq!(u16_at(&bytes, at + 12), when.time);
            let crc = u32_at(&bytes, at + 16);
            let compressed = u32_at(&bytes, at + 20) as usize;
            let size = u32_at(&bytes, at + 24) as usize;
            let name_len = u16_at(&bytes, at + 28) as usize;
            let extra_len = u16_at(&bytes, at + 30) as usize;
            let local = u32_at(&bytes, at + 42) as usize;
            let name = String::from_utf8(bytes[at + 46..at + 46 + name_len].to_vec()).unwrap();
            assert_eq!(u32_at(&bytes, local), LOCAL);
            assert_eq!(
                u32_at(&bytes, local + 14),
                crc,
                "the local header was patched"
            );
            let data_at = local + 30 + u16_at(&bytes, local + 26) as usize;
            let data = &bytes[data_at..data_at + compressed];
            let plain = if deflated {
                let mut out = Vec::new();
                flate2::read::DeflateDecoder::new(data)
                    .read_to_end(&mut out)
                    .unwrap();
                out
            } else {
                data.to_vec()
            };
            assert_eq!(plain.len(), size);
            let mut check = Crc::new();
            check.update(&plain);
            assert_eq!(check.sum(), crc);
            found.push((name, plain));
            at += 46 + name_len + extra_len;
        }
        assert_eq!(found[0], ("IMG-20261205-WA0001.jpg".to_owned(), photo));
        assert_eq!(
            found[1],
            (
                "WhatsApp Chat with Équipe.txt".to_owned(),
                text.into_bytes()
            )
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dos_times() {
        let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 5)
            .unwrap()
            .and_hms_opt(14, 3, 31)
            .unwrap();
        assert_eq!(
            DosTime::from(at),
            DosTime {
                time: (14 << 11) | (3 << 5) | 15,
                date: (46 << 9) | (12 << 5) | 5,
            }
        );
        let early = chrono::NaiveDate::from_ymd_opt(1970, 1, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        assert_eq!(DosTime::from(early).date, (1 << 5) | 1);
    }
}
