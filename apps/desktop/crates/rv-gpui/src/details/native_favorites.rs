//! A room's star on a Vibez server: from its row and from its information.
//! One change at a time, kept until the server takes or refuses it.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_desktop::i18n::t;

use crate::chat::ChatPage;
use crate::chat_native::supports;
use crate::ui::{self, MenuItem};

/// What can be done with a room's star now.
#[derive(Clone, Debug, PartialEq)]
pub enum Star {
    /// Put it (`true`) or take it away, on what the server last said.
    Set { present: bool, membership: String, revision: String },
    /// A change the server has not taken yet, or refused.
    Saved { operation: String, failed: bool },
}

pub fn star(session: &NativeSession, rid: &str) -> Option<Star> {
    if !supports(session, "favorites") {
        return None;
    }
    if let Some(saved) = session.store.favorite_intent(rid).ok().flatten() {
        return Some(Star::Saved { operation: saved.input.operation_id, failed: saved.phase == "failed" });
    }
    let state = session.store.read_state(rid).ok().flatten()?;
    let (membership, revision) = (state.membership_version?, state.favorite_revision?);
    Some(Star::Set { present: !state.favorite, membership, revision })
}

impl Star {
    pub fn label(&self) -> &'static str {
        t(match self {
            Star::Set { present: true, .. } => "rooms.favorite_add",
            Star::Set { present: false, .. } => "rooms.favorite_remove",
            Star::Saved { failed: true, .. } => "rooms.clear",
            Star::Saved { failed: false, .. } => "rooms.resume",
        })
    }

    pub fn note(&self) -> Option<&'static str> {
        match self {
            Star::Set { .. } => None,
            Star::Saved { failed: true, .. } => Some(t("rooms.rejected")),
            Star::Saved { failed: false, .. } => Some(t("rooms.pending")),
        }
    }

    /// Does what the label says; the refusal when it could not.
    pub fn press(&self, session: &NativeSession, rid: &str) -> Result<(), &'static str> {
        let done = match self {
            Star::Set { present, membership, revision } => {
                session.set_favorite_from_state(rid, *present, membership, revision)
            }
            Star::Saved { operation, failed: true } => session.dismiss_failed_favorite(rid, operation).map(|_| ()),
            Star::Saved { operation, failed: false } => {
                let saved = session.store.favorite_intent(rid).ok().flatten();
                if saved.is_none_or(|saved| saved.input.operation_id != *operation) {
                    return Ok(());
                }
                session.resume_favorite(rid)
            }
        };
        done.map_err(|error| {
            t(if error.code() == "favorite_state_changed" { "rooms.conflict" } else { "rooms.failed" })
        })
    }
}

pub fn menu(
    session: Arc<NativeSession>,
    rid: &str,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<ChatPage>,
) {
    let Some(star) = star(&session, rid) else { return };
    let mut items: Vec<_> = star.note().map(MenuItem::heading).into_iter().collect();
    let icon = match &star {
        Star::Set { present: true, .. } => IconName::Star,
        Star::Set { present: false, .. } => IconName::StarOff,
        Star::Saved { failed: true, .. } => IconName::X,
        Star::Saved { failed: false, .. } => IconName::RotateCcw,
    };
    let (page, rid) = (cx.weak_entity(), rid.to_owned());
    items.push(MenuItem::new(icon, star.label(), move |_, cx| {
        if let Err(refusal) = star.press(&session, &rid) {
            let _ = page.update(cx, |page, cx| page.toast(refusal, cx));
        }
    }));
    ui::menu(at, items, window, cx);
}
