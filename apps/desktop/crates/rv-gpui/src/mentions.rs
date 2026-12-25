//! The card shown over a `@mention`: the person's photo and name.

use std::collections::HashMap;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use rv_core::provider::Chat;

use crate::style::{self, fs, readable};
use crate::widgets::{self, TileSize};

/// The names read so far, None while one is asked.
#[derive(Default)]
struct Names(HashMap<String, Option<String>>);

impl Global for Names {}

pub fn preview(username: &str, chat: &Chat, window: &mut Window, cx: &mut App) -> Option<AnyView> {
    if matches!(username, "all" | "here") {
        return None;
    }
    let session = chat.legacy()?.clone();
    let key = format!("{}:{username}", session.info.base_url);
    let known = cx.default_global::<Names>().0.get(&key).cloned();
    if known.is_none() {
        cx.default_global::<Names>().0.insert(key.clone(), None);
        let (s, user) = (session.clone(), username.to_owned());
        cx.spawn(async move |cx| {
            if let Ok(profile) = rv_desktop::on_tokio(async move { s.profile(&user, false).await }).await {
                cx.update(|cx| cx.default_global::<Names>().0.insert(key, profile.name));
            }
        })
        .detach();
    }
    let (chat, username) = (chat.clone(), username.to_owned());
    let card = Tooltip::element(move |window, cx| {
        let key = format!("{}:{username}", chat.info().base_url);
        let name = cx.default_global::<Names>().0.get(&key).cloned().flatten().filter(|name| *name != username);
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(widgets::person(&chat, &username, &username, None, TileSize::Message, window, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .children(
                        name.map(|name| div().text_size(fs(13.5)).font_weight(style::BLACK).child(readable(name))),
                    )
                    .child(
                        div().text_size(fs(11.5)).text_color(rgb(style::MUTED)).child(readable(format!("@{username}"))),
                    ),
            )
    });
    Some(card.build(window, cx))
}
