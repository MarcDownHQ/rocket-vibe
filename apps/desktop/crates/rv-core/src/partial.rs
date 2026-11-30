//! The temporary file a download fills before taking its final name.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

const ATTEMPTS: usize = 16;

/// A new hidden sibling of `dest`, `.<name>.<random>.part`, created empty and
/// exclusively: two transfers to the same file never write into one another.
pub fn sibling(dest: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    let name = dest.file_name().ok_or_else(|| Error::new(ErrorKind::InvalidInput, "no file name"))?;
    let dir = dest.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    for _ in 0..ATTEMPTS {
        let path = dir.join(format!(".{}.{:016x}.part", name.to_string_lossy(), fastrand::u64(..)));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(Error::new(ErrorKind::AlreadyExists, "no free temporary name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_transfer_gets_its_own_hidden_sibling() {
        let dir = std::env::temp_dir().join(format!("rv-partial-{:x}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("report.pdf");
        std::fs::write(&dest, b"kept").unwrap();
        let (first, _) = sibling(&dest).unwrap();
        let (second, _) = sibling(&dest).unwrap();
        assert_ne!(first, second);
        for path in [&first, &second] {
            assert_eq!(path.parent(), Some(dir.as_path()));
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            assert!(name.starts_with(".report.pdf.") && name.ends_with(".part"), "{name}");
        }
        assert_eq!(std::fs::read(&dest).unwrap(), b"kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_path_without_a_file_name_is_refused() {
        assert!(sibling(Path::new("/")).is_err());
    }
}
