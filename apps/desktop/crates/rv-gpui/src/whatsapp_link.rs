//! The WhatsApp device the first desktop builds linked in their own window.

use rv_core::session::SessionInfo;

pub async fn adopt_pilot(_: &[SessionInfo]) -> Option<SessionInfo> {
    None
}
