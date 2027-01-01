//! The chat of a call's room beside the call: its latest messages, kept up to
//! date from the store, and a composer that writes in the room.

use std::sync::Arc;

use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::session::Session;
use tokio::sync::broadcast::error::RecvError;

use crate::chat_rows::text_menu;
use crate::composer::{Composer, ComposerEvent};
use crate::message_list::MessageList;
use crate::rows::RowEvent;
use crate::{style, ui};

/// How many of the room's latest messages the pane shows.
const SHOWN: i64 = 100;

pub struct Pane {
    list: Entity<MessageList>,
    composer: Entity<Composer>,
    _following: Task<()>,
}

impl Pane {
    pub fn new(session: &Arc<Session>, rid: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let chat = Chat::Legacy(session.clone());
        let list = cx.new(|cx| {
            let mut list = MessageList::new(Some(chat.clone()), cx);
            list.set_rows(session.store.messages(rid, SHOWN), cx);
            list
        });
        let composer = cx.new(|cx| {
            let mut composer = Composer::new(&list, window, cx);
            composer.bind(&chat, rid, None, window, cx);
            composer
        });
        cx.subscribe_in(&list, window, |_, list, event: &RowEvent, window, cx| {
            if let RowEvent::Menu { at, link, .. } = event {
                text_menu(*at, list.read(cx).selection_text(), link.clone(), window, cx);
            }
        })
        .detach();
        let (to, room) = (session.clone(), rid.to_owned());
        cx.subscribe(&composer, move |_, _, event: &ComposerEvent, _| {
            if let ComposerEvent::Submit(text) = event {
                let (session, room, text) = (to.clone(), room.clone(), text.clone());
                ui::fire(async move { session.send(&room, &text).await });
            }
        })
        .detach();
        let (mut changes, session, rid) = (session.store.changes(), session.clone(), rid.to_owned());
        let following = cx.spawn(async move |this, cx| {
            loop {
                match changes.recv().await {
                    Ok(change) if !change.rids.contains(&rid) => continue,
                    Err(RecvError::Closed) => return,
                    _ => {}
                }
                let (store, room) = (session.clone(), rid.clone());
                let rows = cx.background_spawn(async move { store.store.messages(&room, SHOWN) }).await;
                let shown =
                    this.update(cx, |this: &mut Pane, cx| this.list.update(cx, |list, cx| list.set_rows(rows, cx)));
                if shown.is_err() {
                    return;
                }
            }
        });
        Pane { list, composer, _following: following }
    }
}

impl Render for Pane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_none()
            .w(px(340.))
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(rgb(style::LINE))
            .bg(rgb(style::WINDOW))
            .child(div().flex_1().min_h_0().child(self.list.clone()))
            .child(self.composer.clone())
    }
}
