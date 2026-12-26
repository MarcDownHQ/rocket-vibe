//! The room list and what stands around it: the brand line, the account
//! block, their menus.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::live::Presence;
use rv_core::provider::Chat;
use rv_core::rooms::Section;
use rv_core::session::Connection;
use rv_core::store::RoomRow;
use rv_desktop::i18n::t;
use rv_desktop::server_rail;

use crate::assets::icon;
use crate::chat::{ChatPage, PageEvent};
use crate::room_row::{self, Line};
use crate::style::{self, fs, readable};
use crate::ui::{self, MenuItem, Pressable, Tasks, tip};
use crate::widgets::{self, TileSize};

/// One entry of the room list: a section's title or a room.
#[derive(Clone)]
pub(crate) enum RoomItem {
    Header { section: Section, title: SharedString, collapsed: bool, count: usize },
    Room(Rc<RoomRow>, Rc<Line>, Option<Presence>),
}

impl RoomItem {
    pub fn rid(&self) -> Option<&str> {
        match self {
            RoomItem::Room(room, ..) => Some(&room.rid),
            RoomItem::Header { .. } => None,
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                RoomItem::Header { section, title, collapsed, count },
                RoomItem::Header { section: s, title: t, collapsed: c, count: n },
            ) => section.key() == s.key() && title == t && collapsed == c && count == n,
            (RoomItem::Room(a, _, p), RoomItem::Room(b, _, q)) => p == q && a == b,
            _ => false,
        }
    }
}

fn section_title(section: &Section) -> SharedString {
    match section {
        Section::Unread => t("rooms.section_unread").into(),
        Section::Favorites => t("rooms.section_favorites").into(),
        Section::Group { name, .. } => name.clone().into(),
        Section::Channels => t("rooms.section_channels").into(),
        Section::Direct => t("rooms.section_direct").into(),
    }
}

impl ChatPage {
    /// Reads the rooms again. Only the rows between the unchanged head and
    /// tail of the list are replaced, so a message moving one room up lays a
    /// few rows out, not all. `force` reads every row's words again even when
    /// the data did not change: they also depend on the E2E lock and on what
    /// people wrote as their status.
    pub fn load_rooms(&mut self, force: bool, cx: &mut Context<Self>) {
        let rows = match &self.chat {
            Some(Chat::Native(_)) => self.native_rooms(),
            Some(Chat::WhatsApp(session)) => session.room_rows().as_ref().clone(),
            Some(Chat::Legacy(session)) => session.store.rooms(),
            None => Vec::new(),
        };
        let changed = force || self.rooms != rows;
        let mut items = Vec::new();
        if let Some(chat) = &self.chat {
            let mut known: HashMap<&str, (&Rc<RoomRow>, &Rc<Line>)> = HashMap::new();
            if !force {
                known.extend(self.items.iter().filter_map(|item| match item {
                    RoomItem::Room(room, line, _) => Some((room.rid.as_str(), (room, line))),
                    RoomItem::Header { .. } => None,
                }));
            }
            let sections = rv_core::rooms::sections(&rows);
            let titled = rv_core::rooms::show_headers(&sections);
            for (section, members) in sections {
                let collapsed = titled && self.collapsed.contains(&section.key());
                if titled {
                    let title = section_title(&section);
                    items.push(RoomItem::Header { section, title, collapsed, count: members.len() });
                }
                if collapsed {
                    continue;
                }
                items.extend(members.into_iter().map(|room| {
                    let presence = room_row::presence(&room, chat);
                    match known.get(room.rid.as_str()).filter(|(old, _)| ***old == room) {
                        Some((old, line)) => RoomItem::Room((*old).clone(), (*line).clone(), presence),
                        None => {
                            let line = Line::of(&room, chat);
                            RoomItem::Room(Rc::new(room), line, presence)
                        }
                    }
                }));
            }
        }
        let (old, new) = (self.items.len(), items.len());
        let head = self.items.iter().zip(&items).take_while(|(a, b)| a.same(b)).count();
        let tail =
            self.items[head..].iter().rev().zip(items[head..].iter().rev()).take_while(|(a, b)| a.same(b)).count();
        self.items = items;
        if head + tail < old.max(new) {
            let top = self.rooms_state.logical_scroll_top();
            self.rooms_state.splice(head..old - tail, new - head - tail);
            // What comes above the first row is seen, not scrolled past.
            if top.item_ix == 0 && top.offset_in_item <= px(0.) {
                self.rooms_state.scroll_to(ListOffset::default());
            }
        }
        if changed {
            crate::badge::set(rv_core::rooms::badge(&rows), cx);
            cx.emit(PageEvent::Unread(rv_core::rooms::unread_rooms(&rows)));
            let native = self.native_session().is_some();
            if let Some(open) = &mut self.current
                && let Some(room) = rows.iter().find(|room| room.rid == open.rid)
            {
                let known = crate::chat::OpenRoom::of(room, native);
                open.name = known.name;
                open.read_only = known.read_only;
                open.encrypted = known.encrypted;
                open.dm_other_uid = known.dm_other_uid;
                open.avatar = known.avatar;
            }
            self.rooms = rows;
        }
        if !self.rooms.is_empty() {
            cx.emit(PageEvent::RoomsLoaded);
        }
        cx.notify();
    }

    pub fn toggle_section(&mut self, section: &Section, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let account = rv_core::collapsed_sections::account(chat.info());
        self.collapsed = rv_core::collapsed_sections::toggle(&rv_desktop::config_dir(), &account, &section.key());
        self.load_rooms(false, cx);
    }

    /// Scrolls the list so the open room's row is seen.
    pub(crate) fn reveal_open_room(&mut self) {
        let rid = self.current_rid();
        if let Some(at) = self.items.iter().position(|item| item.rid().is_some() && item.rid() == rid.as_deref()) {
            self.rooms_state.scroll_to_reveal_item(at);
        }
    }

    /// Whether this account creates channels from the app: a Vibez
    /// server, or Rocket.Chat (`Session::channels_creatable`).
    pub fn creates_channels(&self) -> bool {
        self.native_session().is_some() || self.session().is_some_and(|s| s.channels_creatable())
    }

    pub(crate) fn sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inbox = self.thread_inbox.clone();
        let content = if self.inbox_shown {
            div().flex_1().min_h_0().child(inbox.clone()).into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .pt(px(6.))
                .children(inbox.update(cx, |inbox, cx| inbox.entries(window, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .relative()
                        .child(list(self.rooms_state.clone(), cx.processor(Self::sidebar_item)).size_full())
                        .vertical_scrollbar(&self.rooms_state),
                )
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(style::SIDEBAR))
            .child(self.sidebar_header(cx))
            .child(content)
            .children(self.notice.clone())
            .children(self.voice_bar(window, cx))
            .children(self.account_block(window, cx))
    }

    fn sidebar_header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let hidden = server_rail::hidden();
        let native = self.native_session().is_some();
        let session = self.session();
        let search = session.as_ref().is_some_and(|s| s.search_available());
        let create = native
            || self.whatsapp_session().is_some()
            || session.as_ref().is_some_and(|s| s.direct_messages_available());
        div()
            .flex_none()
            .h(px(47.))
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(8.))
            .when(self.narrow && self.current.is_some(), |bar| {
                bar.child(ui::header_button("forward", IconName::ChevronRight, t("rooms.back_to_room")).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.content_shown = true;
                        cx.notify();
                    }),
                ))
            })
            .child(
                ui::header_button(
                    "rail",
                    if hidden { IconName::PanelLeftOpen } else { IconName::PanelLeftClose },
                    t(if hidden { "rail.show" } else { "rail.hide" }),
                )
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::HideRail(!hidden)))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .child(div().text_size(px(20.)).child(readable("🦄")))
                    .child(widgets::brand(20.)),
            )
            .child(
                ui::header_button("activity", IconName::Bell, t("activity.open"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::Activity))),
            )
            .when(search, |bar| {
                bar.child(
                    ui::header_button(
                        "search-all",
                        IconName::Search,
                        format!("{} (Ctrl+Shift+F)", t("local_search.title")),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.open_local_search(window, cx))),
                )
            })
            .when(create, |bar| {
                bar.child(ui::header_button("new", IconName::Plus, t("rooms.new")).on_click(
                    cx.listener(|this, event: &ClickEvent, window, cx| this.new_menu(event.position(), window, cx)),
                ))
            })
    }

    fn new_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity();
        let mut items = vec![MenuItem::new(IconName::SquarePen, t("rooms.new_message"), {
            let page = page.clone();
            move |window, cx| page.update(cx, |page, cx| page.new_conversation(window, cx))
        })];
        // Creating a room: Vibez and Rocket.Chat servers.
        if self.creates_channels() {
            items.push(MenuItem::new(IconName::Hash, t("rooms.new_channel"), move |window, cx| {
                page.update(cx, |page, cx| page.create_channel(window, cx));
            }));
        }
        ui::menu(at, items, window, cx);
    }

    fn sidebar_item(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.items.get(at).cloned() {
            Some(RoomItem::Header { section, title, collapsed, count }) => {
                self.section_header(at, section, title, collapsed, count, cx)
            }
            Some(RoomItem::Room(room, line, _)) => self.sidebar_room(at, room, &line, window, cx),
            None => div().into_any_element(),
        }
    }

    /// A section title that folds its rooms away; folded, it tells how many
    /// there are. On Channels and Direct messages, a "+" creates one there.
    fn section_header(
        &mut self,
        at: usize,
        section: Section,
        title: SharedString,
        collapsed: bool,
        count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let native = self.native_session().is_some();
        let session = self.session();
        let channels = matches!(section, Section::Channels);
        let add = match &section {
            Section::Channels if self.creates_channels() => Some(t("rooms.new_channel")),
            Section::Direct if native || session.is_none_or(|s| s.direct_messages_available()) => {
                Some(t("rooms.new_message"))
            }
            _ => None,
        };
        // The list does not count a row's margins: the space above is padding.
        let header = div()
            .id(("section", at))
            .pressable(Role::Button)
            .aria_label(title.clone())
            .aria_expanded(!collapsed)
            .w_full()
            .flex()
            .items_center()
            .gap(px(4.))
            .min_h(px(if add.is_some() { 28. } else { 24. }))
            .pl(px(18.))
            .pr(px(19.))
            .cursor_pointer()
            .text_color(rgb(style::MUTED))
            .rounded(px(18.))
            .hover(|header| header.bg(style::alpha(style::RAISED, 0.6)).text_color(rgb(style::NAME)))
            .child(
                icon(if collapsed { IconName::ChevronRight } else { IconName::ChevronDown })
                    .size(px(13.))
                    .text_color(rgb(style::DIM)),
            )
            .child(div().text_size(fs(11.5)).font_weight(style::BLACK).child(readable(title)))
            .when(collapsed, |header| {
                header.child(
                    div()
                        .ml(px(4.))
                        .px(px(7.))
                        .rounded_full()
                        .bg(rgb(style::RAISED))
                        .text_size(fs(11.))
                        .font_weight(style::BOLD)
                        .text_color(rgb(style::DIM))
                        .child(readable(count.to_string())),
                )
            })
            .child(div().flex_1())
            .children(add.map(|tooltip| {
                ui::icon_button(("section-add", at), IconName::Plus, tooltip)
                    .with_size(px(22.))
                    .size(px(24.))
                    .text_color(rgb(style::MUTED))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        if channels {
                            this.create_channel(window, cx);
                        } else {
                            this.new_conversation(window, cx);
                        }
                    }))
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_section(&section, cx)));
        div().w_full().pt(px(11.)).pb(px(1.)).child(header).into_any_element()
    }

    fn sidebar_room(
        &mut self,
        at: usize,
        room: Rc<RoomRow>,
        line: &Line,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(chat) = self.chat.clone() else { return div().into_any_element() };
        let selected = self.shows_room() && self.current_rid().as_deref() == Some(&room.rid);
        let voice = self.voice_members(&room.rid, window, cx);
        let (rid, asked) = (room.rid.clone(), room.clone());
        div()
            .px(px(8.))
            .py(px(1.))
            .child(
                div()
                    .id(("room", at))
                    .pressable(Role::Button)
                    .aria_label(room.name.clone())
                    .aria_selected(selected)
                    .rounded(px(18.))
                    .cursor_pointer()
                    .map(|row| {
                        if selected {
                            row.bg(rgb(style::RAISED))
                        } else {
                            row.hover(|row| row.bg(style::alpha(style::RAISED, 0.6)))
                        }
                    })
                    .on_click(cx.listener(move |this, _, window, cx| this.pick_room(&rid, window, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.room_menu(&asked, event.position, window, cx);
                        }),
                    )
                    .child(room_row::row(&room, line, &chat, selected, window, cx))
                    .children(voice),
            )
            .into_any_element()
    }

    /// A right click on a room offers to star it, or to take the star away, and
    /// on Rocket.Chat to mark it unread, or read when something in it is unread.
    fn room_menu(&mut self, room: &RoomRow, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let session = match self.chat.clone() {
            Some(Chat::Legacy(session)) => session,
            Some(Chat::Native(_)) => return self.native_room_menu(room, at, window, cx),
            Some(Chat::WhatsApp(_)) => return self.whatsapp_room_menu(room, at, window, cx),
            None => return,
        };
        let (favorite, unread) = (room.favorite, room.unread > 0 || room.alert);
        let marks = session.unread_marks_available();
        let mut items = vec![MenuItem::new(
            if favorite { IconName::StarOff } else { IconName::Star },
            t(if favorite { "rooms.favorite_remove" } else { "rooms.favorite_add" }),
            {
                let rid = room.rid.clone();
                move |_, _| {
                    let (session, rid) = (session.clone(), rid.clone());
                    ui::fire(async move {
                        if let Err(error) = session.set_favorite(&rid, !favorite).await {
                            eprintln!("Favorite not changed: {error}");
                        }
                    });
                }
            },
        )];
        if marks {
            let (page, rid) = (cx.entity(), room.rid.clone());
            items.push(MenuItem::new(
                if unread { IconName::MailOpen } else { IconName::Mail },
                t(if unread { "rooms.mark_read" } else { "rooms.mark_unread" }),
                move |window, cx| page.update(cx, |page, cx| page.mark_room(&rid, !unread, window, cx)),
            ));
        }
        ui::menu(at, items, window, cx);
    }

    fn account_block(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let chat = self.chat.clone()?;
        let info = chat.info().clone();
        let host = match &chat {
            Chat::WhatsApp(_) => "WhatsApp".to_owned(),
            _ => url::Url::parse(&info.base_url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default(),
        };
        let (color, state) = match self.connection {
            Connection::Online => (style::ONLINE, "rooms.online"),
            Connection::Connecting => (style::AWAY, "rooms.connecting"),
            Connection::Offline => (style::OFFLINE, "rooms.offline"),
        };
        let photo = self.own_photo(&chat, window, cx);
        let tile = widgets::tile(&info.username, widgets::initial(&info.username), TileSize::Message, false, photo);
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(14.))
                .py(px(10.))
                .border_t_1()
                .border_color(rgb(style::LINE))
                .child(
                    div()
                        .id("own-presence")
                        .pressable(Role::Button)
                        .aria_label(t("settings.presence"))
                        .cursor_pointer()
                        .tooltip(tip(self
                            .own_presence
                            .map_or(t("settings.presence"), |p| t(&format!("presence.{}", p.as_str())))))
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            this.presence_menu(event.position(), window, cx);
                        }))
                        .child(widgets::with_presence(tile, self.own_presence, style::SIDEBAR)),
                )
                .child(
                    div()
                        .id("account")
                        .pressable(Role::Button)
                        .aria_label(t("rooms.account_menu"))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .cursor_pointer()
                        .text_color(rgb(style::FAINT))
                        .hover(|block| block.text_color(rgb(style::TITLE)))
                        .tooltip(tip(t("rooms.account_menu")))
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            this.account_menu(event.position(), window, cx);
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(fs(13.5))
                                        .font_weight(style::BLACK)
                                        .text_color(rgb(style::TITLE))
                                        .child(readable(info.username.clone())),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(fs(11.5))
                                        .text_color(rgb(style::DIM))
                                        .child(readable(host)),
                                ),
                        )
                        .child(icon(IconName::Settings).size(px(16.))),
                )
                .child(
                    div()
                        .id("connection")
                        .pressable(Role::Button)
                        .aria_label(t(state))
                        .p(px(8.))
                        .cursor_pointer()
                        .tooltip(tip(t(state)))
                        .on_click(cx.listener(|this, _, _, _| match &this.chat {
                            Some(Chat::Native(session)) => session.reconnect(),
                            Some(Chat::Legacy(session)) => session.reconnect_now(),
                            _ => {}
                        }))
                        .child(div().size(px(9.)).rounded_full().bg(rgb(color))),
                ),
        )
    }

    fn own_photo(&self, chat: &Chat, window: &Window, cx: &mut App) -> Option<std::sync::Arc<RenderImage>> {
        match chat {
            Chat::Legacy(session) => {
                let path = session.user_avatar(&session.info.username);
                crate::media::image(&widgets::provider(chat), &path, window, cx)
            }
            Chat::Native(session) => {
                let avatar = session.store.profile_identity(&session.info.user_id).ok()??.avatar_file_id?;
                widgets::native_photo(chat, &avatar, window, cx)
            }
            Chat::WhatsApp(session) => crate::media::of_bytes(&session.photo(&session.info.user_id)?, cx),
        }
    }

    fn presence_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.presence_busy
            || (self.session().is_none() && self.native_session().is_none_or(|s| !s.profiles_available()))
        {
            return;
        }
        let items = rv_core::account::STATUSES
            .into_iter()
            .filter_map(|status| Some((status, Presence::parse(status)?)))
            .map(|(status, presence)| {
                let page = cx.entity();
                MenuItem::led(
                    move || {
                        div()
                            .w(px(16.))
                            .flex()
                            .justify_center()
                            .child(widgets::presence_dot(presence))
                            .into_any_element()
                    },
                    t(&format!("presence.{status}")),
                    move |_, cx| page.update(cx, |page, cx| page.set_own_presence(status, cx)),
                )
            })
            .collect();
        ui::menu(at, items, window, cx);
    }

    fn set_own_presence(&mut self, status: &'static str, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.clone().filter(|_| !self.presence_busy) else { return };
        self.presence_busy = true;
        let expected = chat.clone();
        cx.work(
            async move {
                match chat {
                    Chat::Legacy(session) => session.set_activity(status).await.map_err(|e| e.to_string()),
                    Chat::Native(session) => {
                        crate::chat_native::set_presence(&session, status).await.map_err(|e| e.to_string())
                    }
                    Chat::WhatsApp(_) => Err(String::new()),
                }
            },
            move |this, result, cx| {
                if !this.shows(&expected) {
                    return;
                }
                this.presence_busy = false;
                if let Ok(status) = &result {
                    this.show_own_presence(status, cx);
                }
                this.toast(t(if result.is_ok() { "settings.saved" } else { "settings.save_failed" }), cx);
            },
        );
    }

    /// The account block's menu, shown at once: settings, the server
    /// administration for an administrator, sign out. Whether I administer
    /// is asked once per account (never on Mattermost, which has no
    /// administration here); the row joins an open menu when the answer comes.
    fn account_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity();
        ui::popup(
            at,
            Anchor::BottomLeft,
            move |_, cx| {
                let items = page.read(cx).account_items(&page);
                ui::menu_rows(&items)
            },
            window,
            cx,
        );
        if self.administrator.is_some()
            || self.whatsapp_session().is_some()
            || self.session().is_some_and(|s| s.info.mattermost.is_some())
        {
            return;
        }
        let (Some(admin), Some(expected)) = (self.admin(), self.chat.clone()) else { return };
        cx.work_in(window, async move { admin.is_admin().await }, move |this, administrator, window, cx| {
            if this.shows(&expected) {
                this.administrator = Some(administrator);
                ui::refresh_popup(window, cx);
            }
        });
    }

    fn account_items(&self, page: &Entity<Self>) -> Vec<MenuItem> {
        let act = |run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let page = page.clone();
            move |window: &mut Window, cx: &mut App| page.update(cx, |page, cx| run(page, window, cx))
        };
        let whatsapp = self.whatsapp_session().is_some();
        let mut items = vec![MenuItem::new(IconName::Settings, t("settings.title"), act(Self::open_settings))];
        // A WhatsApp account: the app's settings, then unlinking.
        if !whatsapp {
            items.push(MenuItem::new(IconName::AlarmClock, t("reminders.title"), act(Self::open_reminders)));
            if self.administrator == Some(true) {
                items.push(MenuItem::new(IconName::Server, t("admin.title"), act(Self::open_admin)));
            }
        }
        items.push(MenuItem::new(
            IconName::LogOut,
            t(if whatsapp { "wa.logout" } else { "rooms.sign_out" }),
            act(|page, _, cx| page.sign_out(cx)),
        ));
        items
    }
}
