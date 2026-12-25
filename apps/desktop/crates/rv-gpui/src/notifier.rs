//! Desktop notifications.

pub mod pictures;

use std::rc::Rc;

use gpui_kit::App;
use rv_core::notify::Incoming;
use rv_core::reminders::Fired;

pub use pictures::Pictures;

pub struct Notifier {}

impl Notifier {
    pub fn new(_: &mut App) -> Rc<Self> {
        Rc::new(Notifier {})
    }

    /// Who shows the notifications, in words.
    pub fn describe(&self, _done: impl FnOnce(String, &mut App) + 'static, _: &mut App) {}

    /// Shows one, for the user to see that they show.
    pub fn test(&self, _: &mut App) {}

    /// The app's own cards rather than the system's.
    pub fn set_custom(&self, _enabled: bool, _: &mut App) -> std::io::Result<()> {
        Ok(())
    }

    pub fn show(&self, _: &Incoming, _: &Pictures, _: &mut App) {}

    /// A reminder that came due: a click follows its link.
    pub fn remind(&self, _: &Fired, _: &mut App) {}

    pub fn withdraw(&self, _rid: &str, _: &mut App) {}

    /// A call ringing in the room `rid` while the window is not in front;
    /// `message` is the one that announced it, if any.
    pub fn show_call(&self, _rid: &str, _message: &str, _caller: &str, _: &mut App) {}

    pub fn withdraw_call(&self, _: &mut App) {}

    pub fn clear(&self, _: &mut App) {}
}

/// The window's notifier, for the settings' test and diagnostics.
pub fn current(_: &App) -> Option<Rc<Notifier>> {
    None
}

pub fn custom_enabled() -> bool {
    false
}

/// Whether notifications play the app's own sound rather than the system's.
pub fn own_sound() -> bool {
    false
}

pub fn set_own_sound(_: bool) {}

/// Where the system lets the user allow or silence the app's notifications.
pub fn system_settings_uri() -> Option<&'static str> {
    None
}
