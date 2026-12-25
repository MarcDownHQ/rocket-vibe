//! What the user chose for the server rail, shared with the SwiftUI app: the
//! rail hidden or not, and the muted accounts.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use rv_core::session::SessionInfo;

use crate::config_dir;
use crate::secrets::account_key;

fn hidden_file() -> std::path::PathBuf {
    config_dir().join("hide-server-rail")
}

fn now_ms() -> i64 {
    glib::real_time() / 1000
}

thread_local! {
    /// The mutes as `mutes` last read them: notifications, rings and the badge
    /// ask here, not the file, and compare a timed mute's end with the clock
    /// (a computer that slept past it is no longer muted).
    static MUTES: RefCell<HashMap<String, rv_core::account_mute::Mute>> = RefCell::default();
}

/// The account's mute now (`rv_core::account_mute`), shared with the SwiftUI app.
pub fn mute_of(info: &SessionInfo) -> Option<rv_core::account_mute::Mute> {
    use rv_core::account_mute::Mute;
    let mute = MUTES.with_borrow(|mutes| mutes.get(&account_key(info)).copied())?;
    match mute {
        Mute::Until(end) if end <= now_ms() => None,
        _ => Some(mute),
    }
}

/// Whether the account is muted now: no notification, sound or ring.
pub fn is_muted(info: &SessionInfo) -> bool {
    mute_of(info).is_some()
}

/// Mutes the account until `until` (ms), or until unmuted with None; `mutes`
/// reads it back.
pub fn mute(info: &SessionInfo, until: Option<i64>) {
    rv_core::account_mute::mute(&config_dir(), &account_key(info), until);
}

pub fn unmute(info: &SessionInfo) {
    rv_core::account_mute::unmute(&config_dir(), &account_key(info));
}

/// Reads the mutes (the SwiftUI app may have changed them): the muted
/// accounts' keys now, and the earliest end of a timed mute.
pub fn mutes() -> (HashSet<String>, Option<i64>) {
    use rv_core::account_mute::Mute;
    let active = rv_core::account_mute::active(&config_dir(), now_ms());
    let next = active
        .values()
        .filter_map(|mute| match mute {
            Mute::Until(end) => Some(*end),
            Mute::Forever => None,
        })
        .min();
    let keys = active.keys().cloned().collect();
    MUTES.replace(active);
    (keys, next)
}

/// The user's choice to hide the rail, shared with the SwiftUI app.
pub fn hidden() -> bool {
    hidden_file().exists()
}

/// Keeps the choice for the next launch.
pub fn set_hidden(hide: bool) {
    let file = hidden_file();
    if hide {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, "");
    } else {
        let _ = std::fs::remove_file(file);
    }
}
