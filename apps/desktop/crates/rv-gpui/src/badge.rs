//! The unread count on the app's icon, or a dot for plain unread: the Windows
//! taskbar and the macOS dock through rv-native. On Linux, docks that read
//! the Unity launcher protocol (KDE Plasma, Dash to Dock, Plank) show the
//! count; it has no dot. `rv_desktop::badge` adds up the accounts.

use std::collections::HashSet;

use gpui_kit::App;
use rv_core::rooms::Badge;
use rv_desktop::badge;

/// The open account's badge, from its room list.
pub fn set(badge: Badge, _: &mut App) {
    badge::set(badge);
    show();
}

/// Which account is open: its own badge comes from `set`.
pub fn set_open(key: Option<String>, _: &mut App) {
    badge::set_open(key);
    show();
}

/// An account's badge from the background, or None once it is gone.
pub fn set_account(key: &str, badge: Option<Badge>, _: &mut App) {
    badge::set_account(key, badge);
    show();
}

/// The muted accounts now, the open one included.
pub fn set_muted(keys: HashSet<String>, _: &mut App) {
    badge::set_muted(keys);
    show();
}

fn show() {
    let Some((count, dot)) = badge::changed() else { return };
    #[cfg(target_os = "linux")]
    {
        let _ = dot;
        launcher::show(count);
    }
    #[cfg(not(target_os = "linux"))]
    rv_native::badge(count, dot);
}

#[cfg(target_os = "linux")]
mod launcher {
    use std::collections::HashMap;
    use std::sync::OnceLock;

    use tokio::sync::watch;
    use zbus::zvariant::Value;

    /// One task sends the counts, so the last one sent is the last one set.
    pub fn show(count: i64) {
        static COUNT: OnceLock<watch::Sender<i64>> = OnceLock::new();
        let sender = COUNT.get_or_init(|| {
            let (sender, mut counts) = watch::channel(0);
            crate::ui::fire(async move {
                while counts.changed().await.is_ok() {
                    let count = *counts.borrow_and_update();
                    send(count).await;
                }
            });
            sender
        });
        sender.send_replace(count);
    }

    async fn send(count: i64) {
        let Some(bus) = crate::instance::bus::connection() else { return };
        let app = format!("application://{}.desktop", rv_desktop::APP_ID);
        let properties = HashMap::from([("count", Value::from(count)), ("count-visible", Value::from(count > 0))]);
        let (path, interface) = ("/com/rocketvibe/app/launcherentry", "com.canonical.Unity.LauncherEntry");
        let _ = bus.emit_signal(None::<&str>, path, interface, "Update", &(app, properties)).await;
    }
}
