//! "New conversation": finding people and public channels, then opening the
//! DM or joining the channel, or picking several people for a group DM.

use std::collections::HashSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::rooms::Found;
use rv_core::session::GROUP_DM_MAX;
use rv_desktop::i18n::{t, tf};

use crate::assets::icon;
use crate::chat::ChatPage;
use crate::panels;
use crate::style::{self, fs, readable};
use crate::ui::Pressable;
use crate::ui::Tasks;
use crate::widgets::{self, TileSize};

const DEBOUNCE_MS: u64 = 300;

struct Spotlight {
    page: WeakEntity<ChatPage>,
    chat: Chat,
    /// Rooms I am in already.
    joined: HashSet<String>,
    /// The server has channels to create from here.
    creates: bool,
    /// The people picked together, where the server opens group DMs.
    picked: Option<Vec<String>>,
    /// One more was picked than a group takes.
    full: bool,
    placeholder: &'static str,
    field: Entity<InputState>,
    found: Vec<Found>,
    status: Option<&'static str>,
    generation: u64,
    scroll: ScrollHandle,
}

pub fn open(page: &mut ChatPage, window: &mut Window, cx: &mut Context<ChatPage>) {
    let Some(chat) = page.chat.clone() else { return };
    let session = chat.legacy();
    let teams = session.is_some_and(|session| session.info.teams.is_some());
    let placeholder = t(if teams { "teams.search" } else { "spotlight.placeholder" });
    let picked = session.filter(|session| session.group_dms_supported()).map(|_| Vec::new());
    let field = panels::field(placeholder, window, cx);
    let (creates, joined) = (page.creates_channels(), page.rooms.iter().map(|room| room.rid.clone()).collect());
    let page = cx.weak_entity();
    let view = cx.new(|cx| {
        cx.subscribe(&field, |this: &mut Spotlight, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.typed(cx);
            }
        })
        .detach();
        Spotlight {
            page,
            chat,
            joined,
            creates,
            picked,
            full: false,
            placeholder,
            field: field.clone(),
            found: Vec::new(),
            status: None,
            generation: 0,
            scroll: ScrollHandle::new(),
        }
    });
    panels::open(t("rooms.new"), 420., view, &field, window, cx);
}

/// Adds `name` to a group or takes it out; false when the group is full.
fn toggle(picked: &mut Vec<String>, name: &str) -> bool {
    if let Some(at) = picked.iter().position(|known| known == name) {
        picked.remove(at);
    } else if picked.len() >= GROUP_DM_MAX {
        return false;
    } else {
        picked.push(name.to_owned());
    }
    true
}

impl Spotlight {
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        cx.later(DEBOUNCE_MS, move |this, cx| {
            if this.generation != generation {
                return;
            }
            let query = this.field.read(cx).value().trim().to_owned();
            if query.is_empty() {
                this.found.clear();
                this.status = None;
                return cx.notify();
            }
            let chat = this.chat.clone();
            cx.work(async move { chat.spotlight(&query).await }, move |this, found, cx| {
                if this.generation != generation {
                    return;
                }
                this.status = match &found {
                    Ok(found) => found.is_empty().then_some("spotlight.none"),
                    Err(e) if e.error.as_deref() == Some(rv_core::slack::NOT_SUPPORTED) => {
                        Some("spotlight.unsupported")
                    }
                    Err(_) => Some("spotlight.failed"),
                };
                this.found = found.unwrap_or_default();
                this.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            });
        });
    }

    fn toggle(&mut self, username: &str, cx: &mut Context<Self>) {
        if let Some(picked) = &mut self.picked {
            self.full = !toggle(picked, username);
            cx.notify();
        }
    }

    fn pick(&mut self, found: Found, window: &mut Window, cx: &mut Context<Self>) {
        if let Found::User { username, .. } = &found
            && self.picked.as_ref().is_some_and(|picked| !picked.is_empty())
        {
            return self.toggle(username, cx);
        }
        window.close_dialog(cx);
        let _ = self.page.update(cx, |page, cx| {
            if page.shows(&self.chat) {
                page.go_to(found, window, cx);
            }
        });
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(usernames) = self.picked.clone().filter(|picked| !picked.is_empty()) else { return };
        window.close_dialog(cx);
        let _ = self.page.update(cx, |page, cx| {
            if page.shows(&self.chat) {
                page.go_to_group(usernames, window, cx);
            }
        });
    }

    fn group(&self, picked: &[String], cx: &mut Context<Self>) -> Div {
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().flex().flex_wrap().gap(px(6.)).children(picked.iter().enumerate().map(
                |(at, name)| {
                    let username = name.clone();
                    div()
                        .id(("picked", at))
                        .pressable(Role::Button)
                        .aria_label(format!("{} {name}", t("group_dm.remove")))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded_full()
                        .bg(rgb(style::RAISED))
                        .hover(|chip| chip.bg(rgb(style::BORDER)))
                        .cursor_pointer()
                        .text_size(fs(13.))
                        .tooltip(crate::ui::tip(t("group_dm.remove")))
                        .child(readable(name.clone()))
                        .child(icon(IconName::X).size(px(12.)))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle(&username, cx)))
                },
            )))
            .child(
                Button::new("group-start")
                    .primary()
                    .label(t("group_dm.start"))
                    .on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
            )
    }

    fn row(&self, at: usize, found: &Found, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let (tile, title, detail) = match found {
            Found::User { username, name, .. } => {
                let photo =
                    self.chat.legacy().and_then(|_| widgets::person_photo(&self.chat, username, None, window, cx));
                (
                    widgets::tile(username, widgets::initial(username), TileSize::Message, false, photo),
                    name.clone().unwrap_or_else(|| username.clone()),
                    format!("@{username}"),
                )
            }
            Found::Room { id, name, .. } => (
                widgets::tile(name, "#", TileSize::Message, false, None),
                name.clone(),
                if self.joined.contains(id) { String::new() } else { t("spotlight.join").to_owned() },
            ),
        };
        let check = match (&self.picked, found) {
            (Some(picked), Found::User { username, .. }) => {
                let (on, username) = (picked.contains(username), username.clone());
                Some(
                    div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(
                        Checkbox::new(("group-add", at))
                            .checked(on)
                            .accessibility_label(t("group_dm.add"))
                            .tooltip(t("group_dm.add"))
                            .on_click(cx.listener(move |this, _: &bool, _, cx| {
                                cx.stop_propagation();
                                this.toggle(&username, cx);
                            })),
                    ),
                )
            }
            _ => None,
        };
        let picked = found.clone();
        div()
            .id(("found", at))
            .pressable(Role::Button)
            .aria_label(title.clone())
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(8.))
            .cursor_pointer()
            .hover(|row| row.bg(rgb(style::RAISED)))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(picked.clone(), window, cx)))
            .child(tile)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(fs(15.))
                            .font_weight(style::BOLD)
                            .text_color(rgb(style::NAME))
                            .child(readable(title)),
                    )
                    .when(!detail.is_empty(), |names| {
                        names.child(
                            div().truncate().text_size(fs(12.5)).text_color(rgb(style::MUTED)).child(readable(detail)),
                        )
                    }),
            )
            .children(check)
    }
}

impl Render for Spotlight {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let group = self.picked.clone().filter(|picked| !picked.is_empty()).map(|picked| self.group(&picked, cx));
        let status = if self.full {
            Some(tf("group_dm.full", &[("n", &GROUP_DM_MAX.to_string())]))
        } else {
            self.status.map(|key| t(key).to_owned())
        };
        let rows: Vec<_> = self.found.iter().enumerate().map(|(at, found)| self.row(at, found, window, cx)).collect();
        let results = if rows.is_empty() { div() } else { panels::boxed().children(rows) };
        panels::column(410.)
            .child(panels::search_box(&self.field, self.placeholder))
            .children(group)
            .children(status.map(panels::hint))
            .child(panels::scroll("found", &self.scroll, results))
            .when(self.creates, |column| {
                column.child(Button::new("create-channel").label(t("native.create")).on_click(cx.listener(
                    |this, _, window, cx| {
                        window.close_dialog(cx);
                        let _ = this.page.update(cx, |page, cx| page.create_channel(window, cx));
                    },
                )))
            })
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_group_takes_people_once_and_no_more_than_it_holds() {
        let mut picked = Vec::new();
        assert!(toggle(&mut picked, "ann") && toggle(&mut picked, "bob"));
        assert!(toggle(&mut picked, "ann"));
        assert_eq!(picked, ["bob"]);
        for at in 1..GROUP_DM_MAX {
            assert!(toggle(&mut picked, &format!("p{at}")));
        }
        assert!(!toggle(&mut picked, "one too many"));
        assert_eq!(picked.len(), GROUP_DM_MAX);
        assert!(toggle(&mut picked, "bob"), "someone can still leave");
    }
}
