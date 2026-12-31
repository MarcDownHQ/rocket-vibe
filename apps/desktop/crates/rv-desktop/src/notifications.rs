//! How notifications look and sound here, and the pictures they show.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

pub mod pictures;

pub use pictures::Pictures;

#[derive(Default)]
pub struct RoomNotices(RefCell<HashMap<String, Rc<()>>>);

impl RoomNotices {
    pub fn begin(&self, room: &str) -> Weak<()> {
        let current = Rc::new(());
        let ticket = Rc::downgrade(&current);
        self.0.borrow_mut().insert(room.to_owned(), current);
        ticket
    }

    pub fn withdraw(&self, room: &str) {
        self.0.borrow_mut().remove(room);
    }

    pub fn take(&self) -> impl Iterator<Item = String> {
        self.0.take().into_keys()
    }
}

fn sound_off_file() -> std::path::PathBuf {
    glib::user_config_dir().join("rocket-vibe-rs").join("notification-sound-off")
}

fn custom_file() -> std::path::PathBuf {
    glib::user_config_dir().join("rocket-vibe-rs").join("notification-style")
}

/// Whether RocketVibe's own cards stand in for the system's notifications (Windows).
pub fn custom_enabled() -> bool {
    cfg!(windows) && std::fs::read_to_string(custom_file()).is_ok_and(|s| s.trim() == "rocketvibe")
}

pub fn set_custom(enabled: bool) -> std::io::Result<()> {
    let file = custom_file();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, if enabled { "rocketvibe" } else { "system" })
}

/// Whether notifications play the app's own sound rather than the
/// system's (Windows, where toasts can be made silent).
pub fn own_sound() -> bool {
    cfg!(windows) && !sound_off_file().exists()
}

pub fn set_own_sound(on: bool) {
    if on {
        let _ = std::fs::remove_file(sound_off_file());
    } else if let Some(dir) = sound_off_file().parent() {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(sound_off_file(), "");
    }
}

/// Where the system lets the user allow or silence the app's notifications.
pub fn system_settings_uri() -> Option<&'static str> {
    if cfg!(windows) {
        Some("ms-settings:notifications")
    } else if cfg!(target_os = "macos") {
        Some("x-apple.systempreferences:com.apple.Notifications-Settings.extension")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_cannot_restore_a_replaced_or_withdrawn_notification() {
        let rooms = RoomNotices::default();
        let first = rooms.begin("account:a");
        let other = rooms.begin("account:b");
        let next = rooms.begin("account:a");
        assert!(first.upgrade().is_none());
        assert!(next.upgrade().is_some());
        rooms.withdraw("account:a");
        assert!(next.upgrade().is_none());
        assert!(other.upgrade().is_some());
        assert_eq!(rooms.take().collect::<Vec<_>>(), ["account:b"]);
        assert!(other.upgrade().is_none());
    }
}
