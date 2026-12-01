//! The file listing the keychain keys of the signed-in accounts and of the
//! sign-outs kept for replay, for keychains that cannot list their items
//! (macOS, Windows). Shared by the GTK and SwiftUI apps.

use std::path::{Path, PathBuf};

fn file(config: &Path) -> PathBuf {
    config.join("accounts")
}

pub fn read(config: &Path) -> Vec<String> {
    std::fs::read_to_string(file(config))
        .map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// Under a lock shared by every process of either app, so that two writers
/// never drop each other's keys.
pub fn edit(config: &Path, change: impl FnOnce(&mut Vec<String>)) -> std::io::Result<()> {
    std::fs::create_dir_all(config)?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(config.join("accounts.lock"))?;
    lock.lock()?;
    let before = read(config);
    let mut keys = before.clone();
    change(&mut keys);
    if keys == before {
        return Ok(());
    }
    std::fs::write(file(config), keys.join("\n"))
}
