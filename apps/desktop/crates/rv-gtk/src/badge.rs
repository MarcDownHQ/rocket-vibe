//! The unread count on the app's icon, or a dot for plain unread: the Windows
//! taskbar and the macOS dock through rv-native. On Linux, docks that read
//! the Unity launcher protocol (KDE Plasma, Dash to Dock, Plank) show the
//! count; it has no dot. `rv_desktop::badge` adds up the accounts.

use rv_core::rooms::Badge;
use rv_desktop::badge;

/// The muted accounts now, the open one included.
pub fn set_muted(keys: std::collections::HashSet<String>) {
    badge::set_muted(keys);
    show();
}

/// The open account's badge, from its room list.
pub fn set(badge: Badge) {
    badge::set(badge);
    show();
}

/// Which account is open: its own badge comes from `set`.
pub fn set_open(key: Option<String>) {
    badge::set_open(key);
    show();
}

/// An account's badge from the background, or None once it is gone.
pub fn set_account(key: &str, badge: Option<Badge>) {
    badge::set_account(key, badge);
    show();
}

fn show() {
    let Some((count, dot)) = badge::changed() else { return };
    #[cfg(target_os = "linux")]
    {
        let _ = dot;
        unity(count);
    }
    #[cfg(not(target_os = "linux"))]
    rv_native::badge(count, dot);
}

#[cfg(target_os = "linux")]
fn unity(count: i64) {
    use gtk::prelude::*;
    use gtk::{gio, glib};
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>) else { return };
    let properties = glib::VariantDict::new(None);
    properties.insert("count", count);
    properties.insert("count-visible", count > 0);
    let app = format!("application://{}.desktop", crate::APP_ID);
    let _ = bus.emit_signal(
        None,
        "/com/rocketvibe/app/launcherentry",
        "com.canonical.Unity.LauncherEntry",
        "Update",
        Some(&glib::Variant::tuple_from_iter([app.to_variant(), properties.end()])),
    );
}
