//! Reactions: the ones used last, offered first over a message's menu, then
//! "+" for any other one.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::emoji_usage::{self, EmojiUsage, QUICK_COUNT};
use rv_core::provider::Chat;
use rv_desktop::i18n::t;

use crate::assets::icon;
use crate::emoji_picker::{self, Pick};
use crate::markdown_view;
use crate::style;
use crate::ui::{Pressable, close_popup, tip};

/// Reacts with a code (`true`) or takes that reaction back.
pub type React = Rc<dyn Fn(&str, bool, &mut Window, &mut App)>;

fn usage(base_url: &str, user_id: &str) -> Arc<EmojiUsage> {
    EmojiUsage::for_account(&rv_desktop::config_dir(), base_url, user_id)
}

/// Keeps a reaction among the ones offered first.
pub fn record(base_url: &str, user_id: &str, code: &str) {
    usage(base_url, user_id).record(code);
}

/// Whether a server takes a standard emoji: Vibez any of them, Rocket.Chat
/// only those it has a name for.
fn takes(vibez: bool, code: &str) -> bool {
    vibez || rv_core::emoji::rc_reaction(code).is_some()
}

/// The codes a message is offered, each with my own reaction as the server
/// keyed it (maybe an alias) when I reacted so already.
fn offered(usage: &EmojiUsage, vibez: bool, mine: &[String], custom: &[String]) -> Vec<(String, Option<String>)> {
    let codes = usage.top_filtered(QUICK_COUNT, |code| match rv_core::emoji::unicode(code) {
        Some(_) => takes(vibez, code),
        None => custom.iter().any(|name| name == code),
    });
    codes
        .into_iter()
        .map(|code| {
            let own = mine.iter().find(|own| emoji_usage::same(own, &code));
            let own = own.map(|own| emoji_usage::normalize(own).to_owned());
            (code, own)
        })
        .collect()
}

/// The reactions offered on one message.
#[derive(Clone)]
pub struct Quick {
    chat: Chat,
    codes: Vec<(String, Option<String>)>,
    custom: Vec<String>,
    react: React,
}

impl Quick {
    /// `custom`: the server's own emoji, empty where a room takes standard ones only.
    pub fn new(chat: Chat, mine: &[String], custom: &[String], react: React) -> Self {
        let info = chat.info();
        let vibez = matches!(chat, Chat::Native(_));
        let codes = offered(&usage(&info.base_url, &info.user_id), vibez, mine, custom);
        Quick { codes, custom: custom.to_vec(), chat, react }
    }

    pub fn row(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let buttons: Vec<_> = self
            .codes
            .iter()
            .map(|(code, own)| {
                let glyph = markdown_view::emoji(code, 20., Some(&self.chat), window, cx);
                let (react, code, own) = (self.react.clone(), code.clone(), own.clone());
                let id = SharedString::from(format!("quick-{code}"));
                button(id, format!(":{code}:").into())
                    .when(own.is_some(), |button| {
                        button.bg(style::alpha(style::PINK, 0.25)).border_1().border_color(rgb(style::PINK))
                    })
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
        let more = self.clone();
        let more = button("quick-more".into(), t("actions.react_more").into())
            .on_click(move |event, window, cx| more.pick(event.position(), window, cx))
            .child(icon(IconName::Plus).size(px(16.)));
        div().flex().gap(px(4.)).px(px(8.)).pt(px(8.)).children(buttons).child(more).into_any_element()
    }

    /// The whole picker, for one reaction.
    fn pick(&self, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
        close_popup(window, cx);
        let vibez = matches!(self.chat, Chat::Native(_));
        let react = self.react.clone();
        emoji_picker::open(
            at,
            Anchor::TopLeft,
            Some(self.chat.clone()),
            self.custom.clone(),
            true,
            Some(Rc::new(move |code: &str| takes(vibez, code))),
            move |chosen, window, cx| {
                let code = match &chosen {
                    Pick::Standard(..) => emoji_usage::canonical(chosen.code()),
                    Pick::Custom(name) => name.clone(),
                };
                react(&code, true, window, cx);
            },
            window,
            cx,
        );
    }
}

fn button(id: SharedString, name: SharedString) -> Stateful<Div> {
    div()
        .id(id)
        .pressable(Role::Button)
        .aria_label(name.clone())
        .size(px(34.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .cursor_pointer()
        .hover(|button| button.bg(rgb(style::BORDER)))
        .tooltip(tip(name))
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_server_is_offered_only_what_it_takes() {
        let usage = EmojiUsage::in_memory();
        for _ in 0..3 {
            usage.record("party_vibe");
        }
        let codes = |custom: &[String]| -> Vec<String> {
            offered(&usage, false, &[], custom).into_iter().map(|(code, _)| code).collect()
        };
        assert!(!codes(&[]).contains(&"party_vibe".to_owned()));
        assert_eq!(codes(&["party_vibe".to_owned()])[0], "party_vibe");
        assert!(codes(&[]).iter().all(|code| rv_core::emoji::rc_reaction(code).is_some()));
    }

    #[test]
    fn my_own_reaction_is_withdrawn_by_the_name_the_server_gave_it() {
        let usage = EmojiUsage::in_memory();
        usage.record("thumbsup");
        let offered = offered(&usage, false, &[":+1:".to_owned()], &[]);
        let own: Vec<_> = offered.iter().filter_map(|(_, own)| own.as_deref()).collect();
        assert_eq!(own, ["+1"]);
    }
}
