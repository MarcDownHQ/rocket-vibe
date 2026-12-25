//! Reactions: the ones used last, offered first over a message's menu.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::emoji_usage::{self, EmojiUsage, QUICK_COUNT};
use rv_core::provider::Chat;

use crate::markdown_view;
use crate::style::{self};
use crate::ui::{close_popup, tip};

/// Reacts with a code (`true`) or takes that reaction back.
pub type React = Rc<dyn Fn(&str, bool, &mut Window, &mut App)>;

fn usage(base_url: &str, user_id: &str) -> Arc<EmojiUsage> {
    EmojiUsage::for_account(&rv_desktop::config_dir(), base_url, user_id)
}

/// Keeps a reaction among the ones offered first.
pub fn record(base_url: &str, user_id: &str, code: &str) {
    usage(base_url, user_id).record(code);
}

/// The reactions offered on one message of a Vibez room.
#[derive(Clone)]
pub struct Quick {
    chat: Chat,
    /// Each with my own reaction as the server keyed it, when I reacted so already.
    codes: Vec<(String, Option<String>)>,
    react: React,
}

impl Quick {
    /// `custom`: the server's own emoji, empty where a room takes standard ones only.
    pub fn new(chat: Chat, mine: &[String], custom: &[String], react: React) -> Self {
        let info = chat.info();
        let codes = usage(&info.base_url, &info.user_id).top_filtered(QUICK_COUNT, |code| {
            rv_core::emoji::unicode(code).is_some() || custom.iter().any(|name| name == code)
        });
        let codes = codes.into_iter().map(|code| {
            let own = mine.iter().find(|own| emoji_usage::same(own, &code));
            let own = own.map(|own| emoji_usage::normalize(own).to_owned());
            (code, own)
        });
        Quick { codes: codes.collect(), chat, react }
    }

    pub fn row(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let buttons: Vec<_> = self
            .codes
            .iter()
            .map(|(code, own)| {
                let glyph = markdown_view::emoji(code, 20., Some(&self.chat), window, cx);
                let (react, code, own) = (self.react.clone(), code.clone(), own.clone());
                let name = SharedString::from(format!(":{code}:"));
                div()
                    .id(SharedString::from(format!("quick-{code}")))
                    .role(Role::Button)
                    .aria_label(name.clone())
                    .size(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(10.))
                    .cursor_pointer()
                    .when(own.is_some(), |button| button.bg(style::alpha(style::PINK, 0.25)))
                    .hover(|button| button.bg(rgb(style::BORDER)))
                    .tooltip(tip(name))
                    .on_click(move |_, window, cx| {
                        close_popup(window, cx);
                        match &own {
                            Some(own) => react(own, false, window, cx),
                            None => react(&code, true, window, cx),
                        }
                    })
                    .child(glyph)
            })
            .collect();
        div().flex().gap(px(4.)).px(px(8.)).pt(px(8.)).children(buttons).into_any_element()
    }
}
