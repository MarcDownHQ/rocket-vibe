//! The server rail: a button per signed-in account down the window's left
//! edge, the open one marked, a dot on another one with unread messages, and
//! "+" to add an account. Every account stays connected in the background
//! (`rv_core::supervisor`), whose unread state lights the dots.
//! A right click on a button asks for its menu.
//! Settings > Accounts can hide it (`server_rail::hidden`); that page still
//! switches and adds accounts.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::rooms::Badge;
use rv_core::server_icon::{self, Icon};
use rv_core::session::SessionInfo;
use rv_core::supervisor::server_label;
use rv_desktop::i18n::{t, tf};
use rv_desktop::secrets::account_key;
use rv_desktop::server_rail::hidden;

use crate::assets::icon;
use crate::media::decode_icon;
use crate::style;
use crate::style::readable;
use crate::ui::{self, MenuItem, Pressable, Tasks, tip};

pub enum RailEvent {
    Switch(SessionInfo),
    Add,
    Toggle,
    Menu(SessionInfo, Point<Pixels>),
}

const LONG_PRESS: std::time::Duration = std::time::Duration::from_millis(500);

pub struct Rail {
    slide: ui::Reveal,
    accounts: Vec<SessionInfo>,
    active: Option<String>,
    /// Each server's own icon once read (`rv_core::server_icon`), shown
    /// while it is read again.
    icons: HashMap<String, Arc<RenderImage>>,
    fallbacks: HashMap<String, Option<Arc<RenderImage>>>,
    /// The photo bytes each account's tile was last drawn from.
    photo_sources: HashMap<String, usize>,
    unread: HashMap<String, Badge>,
    /// The muted accounts (`rv_core::account_mute`): dimmed, a muted mark, no dot.
    muted: HashSet<String>,
    /// A tile held down for a while opens its menu, and is not a click.
    pressed: Option<Task<()>>,
    long: bool,
    /// The disabled accounts (`rv_core::account_disable`): greyed, last, no dot.
    disabled: HashSet<String>,
    /// Bumped by each new account list: a late answer about a list that
    /// changed meanwhile is dropped.
    generation: u64,
}

impl EventEmitter<RailEvent> for Rail {}

/// A button of the rail on its way to another place.
#[derive(Clone)]
struct Dragged {
    key: String,
    picture: Option<Arc<RenderImage>>,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tile(self.picture.clone(), false).opacity(0.8)
    }
}

fn tile(picture: Option<Arc<RenderImage>>, grey: bool) -> Div {
    let holder = div().size(px(44.)).rounded(px(15.)).overflow_hidden();
    match picture {
        Some(picture) => {
            holder.child(img(picture).size(px(44.)).rounded(px(15.)).object_fit(ObjectFit::Cover).grayscale(grey))
        }
        None => holder
            .bg(style::accent_gradient(135.))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(22.))
            .child(readable("🦄")),
    }
}

fn ring(color: u32) -> Vec<BoxShadow> {
    let edge = BoxShadow::new(px(0.), px(0.), rgb(color).into()).spread_radius(px(2.));
    vec![edge]
}

impl Rail {
    pub fn new(_: &mut Context<Self>) -> Self {
        Rail {
            slide: ui::Reveal::new(!hidden(), Instant::now()),
            accounts: Vec::new(),
            active: None,
            icons: HashMap::new(),
            fallbacks: HashMap::new(),
            photo_sources: HashMap::new(),
            unread: HashMap::new(),
            muted: HashSet::new(),
            disabled: HashSet::new(),
            generation: 0,
            pressed: None,
            long: false,
        }
    }

    /// The disabled accounts, before `set_accounts` draws them.
    pub fn set_disabled(&mut self, keys: HashSet<String>) {
        self.disabled = keys;
    }

    pub fn is_disabled(&self, key: &str) -> bool {
        self.disabled.contains(key)
    }

    pub fn set_active(&mut self, active: Option<&SessionInfo>, cx: &mut Context<Self>) {
        self.active = active.map(account_key);
        cx.notify();
    }

    pub fn set_accounts(&mut self, accounts: Vec<SessionInfo>, cx: &mut Context<Self>) {
        self.accounts = accounts;
        for info in &self.accounts {
            self.fallbacks.entry(account_key(info)).or_insert_with(|| match server_icon::fallback(info) {
                Some(mark) => decode_icon(mark),
                None => Some(crate::assets::app_picture()),
            });
        }
        self.reload_icons(cx);
        cx.notify();
    }

    /// Reads every server's icon. One that dropped its icon goes back to the
    /// app's, and a read that concludes nothing (offline, refused) keeps what
    /// is shown.
    pub fn reload_icons(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        // A WhatsApp account has no server icon: its photo comes from `set_photo`.
        for info in self.accounts.iter().filter(|info| !rv_core::whatsapp::is_whatsapp(info)) {
            let (key, info) = (account_key(info), info.clone());
            cx.work(async move { server_icon::fetch(&info).await }, move |this, icon, cx| {
                if this.generation != generation {
                    return;
                }
                match icon {
                    Icon::Image(bytes) => {
                        if let Some(picture) = decode_icon(&bytes) {
                            this.icons.insert(key, picture);
                        }
                    }
                    Icon::Absent => {
                        this.icons.remove(&key);
                    }
                    Icon::Unknown => {}
                }
                cx.notify();
            });
        }
    }

    /// An account's own photo in place of the app's icon (a WhatsApp account).
    pub fn set_photo(&mut self, key: &str, bytes: &Arc<[u8]>, cx: &mut Context<Self>) {
        let source = bytes.as_ptr() as usize;
        if self.photo_sources.get(key) == Some(&source) {
            return;
        }
        let Some(picture) = decode_icon(bytes) else { return };
        self.photo_sources.insert(key.to_owned(), source);
        self.icons.insert(key.to_owned(), picture);
        cx.notify();
    }

    /// Whether the account has unread rooms; the open account's own shows in
    /// its room list, not here.
    pub fn set_unread(&mut self, key: &str, badge: Badge, cx: &mut Context<Self>) {
        self.unread.insert(key.to_owned(), badge);
        cx.notify();
    }

    pub fn forget_unread(&mut self, key: &str, cx: &mut Context<Self>) {
        self.unread.remove(key);
        cx.notify();
    }

    /// The muted accounts now: dimmed, marked, their dot held back.
    pub fn set_muted(&mut self, keys: HashSet<String>, cx: &mut Context<Self>) {
        self.muted = keys;
        cx.notify();
    }

    pub fn step(&self, previous: bool, cx: &mut Context<Self>) {
        if let Some(slot) =
            rv_desktop::server_rail::adjacent_slot(&self.accounts, self.active.as_deref(), &self.disabled, previous)
        {
            self.open_slot(slot, cx);
        }
    }

    /// Opens the account at the rail's `slot` (Ctrl + digit), as its button
    /// does: nothing past the last account or on the open one.
    pub fn open_slot(&self, slot: usize, cx: &mut Context<Self>) {
        if let Some(info) = self.accounts.get(slot).cloned()
            && self.active.as_ref() != Some(&account_key(&info))
        {
            cx.emit(RailEvent::Switch(info));
        }
    }

    /// A button dropped onto another takes its place, kept for the next
    /// launch and for the SwiftUI app.
    fn reorder(&mut self, moved: &str, onto: &str, cx: &mut Context<Self>) {
        let keys: Vec<String> = self.accounts.iter().map(account_key).collect();
        let Some(order) = rv_core::server_rail::reordered(&keys, moved, onto) else { return };
        rv_core::server_rail::save(&rv_desktop::config_dir(), &order);
        self.accounts.sort_by_key(|info| order.iter().position(|key| *key == account_key(info)));
        cx.notify();
    }

    fn button(&self, slot: usize, info: &SessionInfo, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let key = account_key(info);
        let open = self.active.as_ref() == Some(&key);
        let (muted, disabled) = (self.muted.contains(&key), self.disabled.contains(&key));
        let badge = self.unread.get(&key).copied().unwrap_or(Badge::None);
        let server = server_label(info);
        let command = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        let shortcut = rv_core::server_rail::shortcut_digit(slot).map(|digit| format!(" ({command}{digit})"));
        let tooltip = if disabled {
            tf("rail.disabled_tooltip", &[("server", &server), ("user", &info.username)])
        } else {
            format!("{server} · @{}{}", info.username, shortcut.unwrap_or_default())
        };
        let picture = self.icons.get(&key).cloned().or_else(|| self.fallbacks.get(&key).cloned().flatten());
        let dragged = Dragged { key: key.clone(), picture: picture.clone() };
        let (chosen, asked, held) = (info.clone(), info.clone(), info.clone());
        div()
            .id(("account", slot))
            .pressable(Role::Button)
            .aria_label(tooltip.clone())
            .aria_selected(open)
            .relative()
            .flex_none()
            .w_full()
            .flex()
            .justify_center()
            .cursor_pointer()
            .tooltip(tip(tooltip))
            .child(
                div()
                    .relative()
                    .rounded(px(15.))
                    .when(open, |frame| frame.shadow(ring(style::PINK)))
                    .when(!open, |frame| frame.hover(|frame| frame.shadow(ring(0x3A3560))))
                    .child(
                        tile(picture, disabled)
                            .when(muted, |tile| tile.opacity(0.6))
                            .when(disabled, |tile| tile.opacity(0.35)),
                    )
                    .when(!open && !muted && !disabled && badge != Badge::None, |button| {
                        let color = if matches!(badge, Badge::Count(_)) { style::ALERT } else { style::YELLOW };
                        button.child(
                            div()
                                .absolute()
                                .top(px(-3.))
                                .right(px(-3.))
                                .size(px(16.))
                                .rounded_full()
                                .border_2()
                                .border_color(rgb(style::RAIL))
                                .bg(rgb(color)),
                        )
                    })
                    .when(muted, |button| {
                        button.child(
                            div()
                                .absolute()
                                .bottom(px(-4.))
                                .right(px(-4.))
                                .size(px(18.))
                                .rounded_full()
                                .bg(rgb(style::RAIL))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(IconName::BellOff).size(px(13.)).text_color(rgb(style::MUTED))),
                        )
                    }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let (held, at) = (held.clone(), event.position);
                    this.pressed = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(LONG_PRESS).await;
                        let _ = this.update(cx, |this, cx| {
                            this.long = true;
                            cx.emit(RailEvent::Menu(held, at));
                        });
                    }));
                    this.long = false;
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, _| {
                if event.dragging() {
                    this.pressed = None;
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.pressed = None;
                if !open && !std::mem::take(&mut this.long) {
                    cx.emit(RailEvent::Switch(chosen.clone()));
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(RailEvent::Menu(asked.clone(), event.position));
                }),
            )
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| this.reorder(&dragged.key, &key, cx)))
    }
}

fn badge_mark(badge: Badge) -> Option<Div> {
    let count = match badge {
        Badge::None => return None,
        Badge::Dot => return Some(div().flex_none().size(px(9.)).rounded_full().bg(rgb(style::YELLOW))),
        Badge::Count(n) if n > 99 => "99+".to_string(),
        Badge::Count(n) => n.to_string(),
    };
    Some(
        div()
            .flex_none()
            .rounded_full()
            .bg(rgb(style::ALERT))
            .text_color(rgb(style::INK))
            .text_size(px(12.))
            .font_weight(style::BLACK)
            .px(px(5.))
            .child(count),
    )
}

impl Rail {
    fn identity(&self, info: &SessionInfo, show_icon: bool) -> Div {
        let key = account_key(info);
        let picture = self.icons.get(&key).or_else(|| self.fallbacks.get(&key).and_then(Option::as_ref)).cloned();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .when(show_icon, |row| {
                row.child(
                    img(picture.unwrap_or_else(crate::assets::app_picture))
                        .size(px(30.))
                        .rounded(px(9.))
                        .object_fit(ObjectFit::Cover),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(style::fs(14.))
                            .font_weight(style::BOLD)
                            .text_color(rgb(style::TITLE))
                            .child(readable(server_label(info))),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(style::fs(12.))
                            .text_color(rgb(style::MUTED))
                            .child(readable(format!("@{}", info.username))),
                    ),
            )
    }

    fn account_list(&self, rail: &Entity<Self>, window: &Window) -> AnyElement {
        let command = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        let buttons = self.accounts.iter().enumerate().map(|(slot, account)| {
            let key = account_key(account);
            let current = self.active.as_ref() == Some(&key);
            let disabled = self.disabled.contains(&key);
            let muted = self.muted.contains(&key);
            let shortcut = rv_core::server_rail::shortcut_digit(slot).map(|d| format!("{command}{d}"));
            let label = if disabled {
                tf("rail.disabled_tooltip", &[("server", &server_label(account)), ("user", &account.username)])
            } else {
                format!("{} · @{}", server_label(account), account.username)
            };
            let (left, right) = (rail.clone(), rail.clone());
            let (chosen, asked) = (account.clone(), account.clone());
            div()
                .id(("switch-account", slot))
                .pressable(Role::Button)
                .aria_label(label.clone())
                .aria_selected(current)
                .tooltip(tip(label))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(9.))
                .rounded(px(10.))
                .p(px(8.))
                .when(disabled, |row| row.opacity(0.5))
                .relative()
                .when(current, |row| {
                    row.bg(rgb(style::RAISED)).child(
                        div()
                            .absolute()
                            .left(px(1.))
                            .top(px(14.))
                            .bottom(px(14.))
                            .w(px(3.))
                            .rounded_full()
                            .bg(rgb(style::PINK)),
                    )
                })
                .hover(|row| row.bg(rgb(style::BORDER)))
                .child(self.identity(account, true))
                .when(muted, |row| row.child(icon(IconName::BellOff).size(px(14.))))
                .when(!current && !disabled && !muted, |row| {
                    row.children(badge_mark(self.unread.get(&key).copied().unwrap_or(Badge::None)))
                })
                .children(shortcut.map(|text| div().text_size(px(12.)).text_color(rgb(style::MUTED)).child(text)))
                .on_click(move |_, window, cx| {
                    ui::close_popup(window, cx);
                    if !current {
                        left.update(cx, |_, cx| cx.emit(RailEvent::Switch(chosen.clone())));
                    }
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    cx.stop_propagation();
                    ui::close_popup(window, cx);
                    right.update(cx, |_, cx| cx.emit(RailEvent::Menu(asked.clone(), event.position)));
                })
        });
        let (add, toggle) = (rail.clone(), rail.clone());
        let action = t("rail.pin");
        let menu = [
            MenuItem::new(IconName::Plus, t("rail.add"), move |_, cx| add.update(cx, |_, cx| cx.emit(RailEvent::Add))),
            MenuItem::new(IconName::PanelLeftOpen, format!("{action}    {command}Shift+S"), move |_, cx| {
                toggle.update(cx, |_, cx| cx.emit(RailEvent::Toggle))
            }),
        ];
        div()
            .id("switch-accounts")
            .w(px(315.).min(window.viewport_size().width - px(18.)))
            .max_h(px(500.).min(window.viewport_size().height - px(32.)))
            .overflow_y_scroll()
            .p(px(6.))
            .children(buttons)
            .child(ui::menu_rows(&menu))
            .into_any_element()
    }
}

pub fn switcher(rail: &Entity<Rail>, active: Option<&SessionInfo>, cx: &App) -> AnyElement {
    let data = rail.read(cx);
    if !hidden() {
        let rail = rail.clone();
        let shortcut = if cfg!(target_os = "macos") { "⌘⇧S" } else { "Ctrl+Shift+S" };
        return div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(8.))
            .children(active.map(|info| data.identity(info, false)))
            .child(
                ui::header_button("unpin-rail", IconName::PanelLeftClose, format!("{} ({shortcut})", t("rail.unpin")))
                    .on_click(move |_, _, cx| rail.update(cx, |_, cx| cx.emit(RailEvent::Toggle))),
            )
            .into_any_element();
    }
    let keys = data.accounts.iter().map(account_key).collect::<Vec<_>>();
    let current = active.map(account_key);
    let badge = rv_desktop::server_rail::other_badge(
        keys.iter().map(String::as_str),
        current.as_deref(),
        &data.disabled,
        &data.muted,
        &data.unread,
    );
    let label = active
        .map(|a| format!("{} · @{}", server_label(a), a.username))
        .unwrap_or_else(|| t("settings.accounts").to_owned());
    let rail = rail.clone();
    div()
        .id("account-switcher")
        .pressable(Role::Button)
        .aria_label(label.clone())
        .tooltip(tip(label))
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|b| b.bg(rgb(style::RAISED)))
        .children(active.map(|info| data.identity(info, true)))
        .children(badge_mark(badge))
        .child(icon(IconName::ChevronDown).size(px(15.)).text_color(rgb(style::MUTED)))
        .on_click(move |event, window, cx| {
            let rail = rail.clone();
            ui::animated_popup(
                event.position(),
                Anchor::TopLeft,
                move |window, cx| rail.read(cx).account_list(&rail, window),
                window,
                cx,
            );
        })
        .into_any_element()
}

impl Render for Rail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = !hidden();
        let progress = self.slide.progress(shown, Instant::now(), cx.reduce_motion());
        if (shown && progress < 1.) || (!shown && progress > 0.) {
            window.request_animation_frame();
        }
        if self.accounts.is_empty() || progress == 0. {
            return div().into_any_element();
        }
        let buttons: Vec<_> =
            self.accounts.clone().iter().enumerate().map(|(slot, info)| self.button(slot, info, cx)).collect();
        let column = div()
            .id("rail")
            .flex_none()
            .h_full()
            .w(px(65.))
            .py(px(12.))
            .border_r_1()
            .border_color(rgb(style::LINE))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .bg(rgb(style::RAIL))
            .overflow_y_scroll()
            .children(buttons)
            .child(
                div()
                    .id("rail-add")
                    .pressable(Role::Button)
                    .aria_label(t("rail.add"))
                    .flex_none()
                    .size(px(44.))
                    .rounded(px(15.))
                    .bg(rgb(style::CARD))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|add| add.shadow(ring(0x3A3560)))
                    .tooltip(tip(t("rail.add")))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RailEvent::Add)))
                    .child(icon(IconName::Plus).size(px(20.)).text_color(rgb(style::CYAN))),
            );
        div()
            .flex_none()
            .h_full()
            .w(px(65. * progress))
            .overflow_hidden()
            .flex()
            .justify_end()
            .child(column)
            .into_any_element()
    }
}
