//! A call ringing on an account in the background, and how it is answered.

use gpui_kit::*;
use rv_core::session::SessionInfo;

use crate::window::AppWindow;

pub struct BackgroundRing {
    key: String,
}

impl AppWindow {
    pub(crate) fn end_background_ring_of(&mut self, key: &str, _: &mut Window, _: &mut Context<Self>) {
        if self.background_ring.as_ref().is_some_and(|ring| ring.key == key) {
            self.background_ring = None;
        }
    }

    /// A call from the other member of a direct room rings, or stopped.
    pub(crate) fn on_call_ring(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    pub(crate) fn background_call(
        &mut self,
        _: &SessionInfo,
        _: Option<rv_core::call_ring::IncomingCall>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    pub(crate) fn background_voice(
        &mut self,
        _: &SessionInfo,
        _: Option<rv_core::supervisor::VoiceCall>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    /// Each running WhatsApp account's calls ring here, open or in the
    /// background, until they end.
    pub(crate) fn watch_whatsapp_calls(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}
