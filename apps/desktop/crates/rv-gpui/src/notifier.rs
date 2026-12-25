//! Desktop notifications.

pub mod pictures;

use std::rc::Rc;

use gpui_kit::App;
use rv_core::notify::Incoming;

pub use pictures::Pictures;

pub struct Notifier {}

impl Notifier {
    pub fn new(_: &mut App) -> Rc<Self> {
        Rc::new(Notifier {})
    }

    pub fn show(&self, _: &Incoming, _: &Pictures, _: &mut App) {}

    pub fn withdraw(&self, _rid: &str, _: &mut App) {}

    pub fn withdraw_call(&self, _: &mut App) {}

    pub fn clear(&self, _: &mut App) {}
}
