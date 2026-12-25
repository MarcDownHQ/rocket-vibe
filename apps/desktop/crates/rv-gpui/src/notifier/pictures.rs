//! What a notification shows beside its text: the author's photo and the
//! message's picture, as files the system reads.

use std::sync::Arc;

use rv_core::notify::Incoming;
use rv_core::session::Session;

#[derive(Default)]
pub struct Pictures {
    pub avatar: Option<String>,
    pub image: Option<String>,
}

pub async fn fetch(_: Arc<Session>, _: &Incoming) -> Pictures {
    Pictures::default()
}
