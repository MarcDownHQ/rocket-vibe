// One archive keeps the Rust runtime and shared transitive dependencies unique.
pub use rv_crypto_mobile::*;
pub use rv_whatsapp::*;

use rv_voice_mobile::canvas;
use std::ffi::{CStr, CString, c_char};
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::ptr::null_mut;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

// All string inputs are borrowed UTF-8 C strings for the duration of one call.
unsafe fn text<'a>(value: *const c_char) -> Option<&'a str> {
    if value.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(value) }.to_str().ok()
}

fn owned(value: Option<String>) -> *mut c_char {
    value
        .and_then(|v| CString::new(v).ok())
        .map_or(null_mut(), CString::into_raw)
}

/// # Safety
/// The caller returns each string allocated by this library exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rv_free(value: *mut c_char) {
    if !value.is_null() {
        drop(unsafe { CString::from_raw(value) });
    }
}

/// # Safety
/// Inputs point to live C strings. A null markdown requests a read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rv_canvas(
    load: *const c_char,
    markdown: *const c_char,
    session: *const c_char,
    suffix: *const c_char,
    now: i64,
) -> *mut c_char {
    owned(
        std::panic::catch_unwind(|| unsafe {
            if markdown.is_null() {
                canvas::read(text(load)?)
            } else {
                canvas::plan(
                    text(load)?,
                    text(markdown)?,
                    text(session)?,
                    text(suffix)?,
                    now,
                )
            }
        })
        .ok()
        .flatten(),
    )
}

fn archive(target: &str, entries: &str) -> Option<()> {
    let entries: Vec<serde_json::Value> = serde_json::from_str(entries).ok()?;
    let mut zip = ZipWriter::new(File::create_new(target).ok()?);
    for entry in entries {
        let name = entry["name"].as_str()?;
        if name.contains(['\\', '\0', ':']) || name.split('/').any(|p| matches!(p, "" | ".." | "."))
        {
            return None;
        }
        let mut file = File::open(entry["path"].as_str()?).ok()?;
        let modified =
            time::OffsetDateTime::from_unix_timestamp(entry["time"].as_i64()? / 1000).ok()?;
        let method = if entry["compress"].as_bool()? {
            CompressionMethod::Deflated
        } else {
            CompressionMethod::Stored
        };
        let options = SimpleFileOptions::default()
            .compression_method(method)
            .large_file(file.metadata().ok()?.len() >= u32::MAX as u64)
            .last_modified_time(
                zip::DateTime::try_from(time::PrimitiveDateTime::new(
                    modified.date(),
                    modified.time(),
                ))
                .unwrap_or_default(),
            );
        zip.start_file(name, options).ok()?;
        std::io::copy(&mut file, &mut zip).ok()?;
    }
    zip.finish().ok()?.sync_all().ok()
}

/// # Safety
/// Both pointers must remain valid while the archive is being written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rv_zip(target: *const c_char, entries: *const c_char) -> bool {
    std::panic::catch_unwind(|| unsafe { archive(text(target)?, text(entries)?) })
        .ok()
        .flatten()
        .is_some()
}

fn voice_note(pcm: &[i16], output: &Path) -> Option<()> {
    use ogg::writing::{
        PacketWriteEndInfo::{EndPage, EndStream, NormalPacket},
        PacketWriter,
    };
    let mut encoder =
        opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip).ok()?;
    encoder.set_bitrate(opus::Bitrate::Bits(32000)).ok()?;
    let skip = encoder.get_lookahead().ok()? as u16;
    let mut file = File::create_new(output).ok()?;
    let mut writer = PacketWriter::new(&mut file);
    let mut header = b"OpusHead\x01\x01".to_vec();
    header.extend(skip.to_le_bytes());
    header.extend(48000u32.to_le_bytes());
    header.extend([0, 0, 0]);
    writer.write_packet(header, 1, EndPage, 0).ok()?;
    writer
        .write_packet(
            b"OpusTags\x0b\0\0\0rocket-vibe\0\0\0\0".to_vec(),
            1,
            EndPage,
            0,
        )
        .ok()?;
    let total = pcm.len() + skip as usize;
    for offset in (0..total).step_by(960) {
        let mut frame = [0i16; 960];
        if let Some(samples) = pcm.get(offset..) {
            let count = samples.len().min(frame.len());
            frame[..count].copy_from_slice(&samples[..count]);
        }
        let packet = encoder.encode_vec(&frame, 4000).ok()?;
        let end = (offset + 960).min(total);
        let boundary = if end == total {
            EndStream
        } else if end % 48000 == 0 {
            EndPage
        } else {
            NormalPacket
        };
        writer.write_packet(packet, 1, boundary, end as u64).ok()?;
    }
    drop(writer);
    file.flush().ok()
}

/// # Safety
/// PCM points to count mono 48 kHz samples. Output is a live C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rv_voice_note(
    pcm: *const i16,
    count: usize,
    output: *const c_char,
) -> bool {
    if pcm.is_null() || count == 0 || count > 48000 * 3600 {
        return false;
    }
    std::panic::catch_unwind(|| unsafe {
        voice_note(
            std::slice::from_raw_parts(pcm, count),
            Path::new(text(output)?),
        )
    })
    .ok()
    .flatten()
    .is_some()
}

mod voice;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{fs, io::Read};

    fn scratch(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("rv-ios-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn zip_preserves_order_content_and_compression_and_rejects_traversal() {
        let dir = scratch("archive");
        let source = dir.join("source");
        fs::write(&source, b"example").unwrap();
        let entry = |name, compress| json!({"name":name, "path":source, "compress":compress, "time":1700000000000_i64});
        let target = dir.join("out.zip");
        let entries = json!([entry("z", false), entry("a/b", true)]).to_string();
        archive(target.to_str().unwrap(), &entries).unwrap();
        assert!(archive(target.to_str().unwrap(), &entries).is_none());
        let mut zip = zip::ZipArchive::new(File::open(target).unwrap()).unwrap();
        assert_eq!(zip.len(), 2);
        for (index, name, method) in [
            (0, "z", CompressionMethod::Stored),
            (1, "a/b", CompressionMethod::Deflated),
        ] {
            let mut item = zip.by_index(index).unwrap();
            assert_eq!(item.name().unwrap(), name);
            assert_eq!(item.compression(), method);
            let modified = item.last_modified().unwrap();
            assert_eq!(
                (modified.year(), modified.month(), modified.day()),
                (2023, 11, 14)
            );
            assert_eq!(
                (modified.hour(), modified.minute(), modified.second()),
                (22, 13, 20)
            );
            let mut text = String::new();
            item.read_to_string(&mut text).unwrap();
            assert_eq!(text, "example");
        }
        for (i, name) in ["../bad", "/bad", "a/../bad", "a\\b", "a//b"]
            .into_iter()
            .enumerate()
        {
            assert!(
                archive(
                    dir.join(i.to_string()).to_str().unwrap(),
                    &json!([entry(name, false)]).to_string()
                )
                .is_none()
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn whatsapp_state_holds_an_exclusive_lock_until_close() {
        extern "C" fn receive(_: i64, _: *const c_char) {}
        let dir = scratch("whatsapp");
        let file = dir.join("state.bin");
        let path = CString::new(file.to_str().unwrap()).unwrap();
        let key = [7u8; 32];
        // SAFETY: the string and key live through each open, the callback is static.
        let open = || unsafe { rvwa_open(path.as_ptr(), key.as_ptr(), 32, Some(receive)) };
        let handle = open();
        assert!(handle > 0);
        assert_eq!(open(), -1);
        rvwa_close(handle);
        let reopened = open();
        assert!(reopened > 0);
        rvwa_close(reopened);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn opus_duration_excludes_encoder_delay_and_padding() {
        let dir = scratch("opus");
        let path = dir.join("note.ogg");
        voice_note(&[0; 48001], &path).unwrap();
        let mut input = ogg::PacketReader::new(File::open(path).unwrap());
        let head = input.read_packet_expected().unwrap().data;
        assert_eq!(&head[..10], b"OpusHead\x01\x01");
        let skip = u16::from_le_bytes([head[10], head[11]]);
        assert!(
            input
                .read_packet_expected()
                .unwrap()
                .data
                .starts_with(b"OpusTags")
        );
        let mut decoder = opus::Decoder::new(48000, opus::Channels::Mono).unwrap();
        loop {
            let packet = input.read_packet_expected().unwrap();
            assert_eq!(
                decoder.decode(&packet.data, &mut [0; 960], false).unwrap(),
                960
            );
            if packet.last_in_stream() {
                assert_eq!(packet.absgp_page(), 48001 + u64::from(skip));
                break;
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
