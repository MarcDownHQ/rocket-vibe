//! A dialog to pick one of the account's rooms by its name: Ctrl+K and
//! forwarding. Enter takes the first, or the one the arrows reached.

use std::rc::Rc;

use gpui_kit::component::WindowExt;
use gpui_kit::component::input::{InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::store::RoomRow;
use rv_desktop::i18n::t;

use crate::panels;
use crate::room_row;
use crate::style::{self, fs, readable};
use crate::ui::Pressable;
use crate::widgets::{self, TileSize};

/// What sets one use of the picker apart from another.
pub struct Kind {
    pub title: &'static str,
    pub placeholder: &'static str,
    pub none: &'static str,
    pub matches: fn(&[RoomRow], &str) -> Vec<RoomRow>,
    /// The arrows walk the list, and rooms show what is unread in them.
    pub walks: bool,
}

type Picked = Rc<dyn Fn(&str, &mut Window, &mut App)>;

pub struct RoomPicker {
    kind: Kind,
    chat: Chat,
    rooms: Vec<RoomRow>,
    shown: Vec<RoomRow>,
    at: usize,
    field: Entity<InputState>,
    scroll: UniformListScrollHandle,
    picked: Picked,
}

/// `picked` gets the room chosen, once the dialog closed.
pub fn open(
    kind: Kind,
    chat: Chat,
    rooms: Vec<RoomRow>,
    picked: impl Fn(&str, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<RoomPicker> {
    let title = t(kind.title);
    let field = panels::field(t(kind.placeholder), window, cx);
    let view = cx.new(|cx| {
        cx.subscribe_in(&field, window, |this: &mut RoomPicker, field, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                this.shown = (this.kind.matches)(&this.rooms, &field.read(cx).value());
                this.at = 0;
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.pick(this.at, window, cx),
            _ => {}
        })
        .detach();
        RoomPicker {
            shown: (kind.matches)(&rooms, ""),
            kind,
            chat,
            rooms,
            at: 0,
            field: field.clone(),
            scroll: UniformListScrollHandle::new(),
            picked: Rc::new(picked),
        }
    });
    panels::open(title, 420., view.clone(), &field, window, cx);
    view
}

impl RoomPicker {
    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rid) = self.shown.get(at).map(|room| room.rid.clone()) else { return };
        let picked = self.picked.clone();
        window.close_dialog(cx);
        window.defer(cx, move |window, cx| picked(&rid, window, cx));
    }

    fn walk(&mut self, down: bool, cx: &mut Context<Self>) {
        let last = self.shown.len().saturating_sub(1);
        self.at = if down { (self.at + 1).min(last) } else { self.at.saturating_sub(1) };
        self.scroll.scroll_to_item(self.at, ScrollStrategy::Nearest);
        cx.stop_propagation();
        cx.notify();
    }

    fn row(&self, at: usize, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let room = self.shown.get(at)?;
        let selected = self.kind.walks && at == self.at;
        let unread = self.kind.walks && (room.unread > 0 || room.alert);
        let photo = room_row::photo(room, &self.chat, window, cx);
        let encrypted = self.kind.walks && room_row::locked(room, &self.chat);
        let name = SharedString::from(format!("{}{}", if room.kind == "c" { "#" } else { "" }, room.name));
        Some(
            div()
                .id(("picked-room", at))
                .pressable(Role::ListBoxOption)
                .aria_label(name.clone())
                .aria_selected(selected)
                .w_full()
                .h(px(48.))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .cursor_pointer()
                .when(selected, |row| row.bg(rgb(style::BORDER)))
                .when(!selected, |row| row.hover(|row| row.bg(rgb(style::RAISED))))
                .on_click(cx.listener(move |this, _, window, cx| this.pick(at, window, cx)))
                .child(room_row::tile(&room.name, &room.kind, encrypted, TileSize::Message, photo))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(fs(14.))
                        .when(unread, |name| name.font_weight(style::BLACK))
                        .child(readable(name)),
                )
                .when(self.kind.walks && room.unread > 0, |row| {
                    row.child(widgets::unread_badge(room.unread, room.mentions))
                }),
        )
    }
}

impl Render for RoomPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rooms = uniform_list(
            "picked-rooms",
            self.shown.len(),
            cx.processor(|this, range: std::ops::Range<usize>, window, cx| {
                range.filter_map(|at| this.row(at, window, cx)).collect::<Vec<_>>()
            }),
        )
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .track_scroll(&self.scroll)
        .max_h_full();
        panels::column(490.)
            .when(self.kind.walks, |column| {
                column
                    .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.walk(true, cx)))
                    .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.walk(false, cx)))
            })
            .child(panels::search_box(&self.field, t(self.kind.placeholder)))
            .child(if self.shown.is_empty() {
                panels::hint(t(self.kind.none)).into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(panels::boxed().max_h_full().flex().flex_col().child(rooms))
                    .vertical_scrollbar(&self.scroll)
                    .into_any_element()
            })
    }
}
