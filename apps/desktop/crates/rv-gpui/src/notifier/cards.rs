//! RocketVibe's notification cards, small windows of their own. rv-native
//! places them on Windows without taking the focus.

pub mod smoke;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::notify::Incoming;
use rv_desktop::i18n::t;
use rv_desktop::on_tokio;
use rv_native::Event;

use super::Pictures;
use crate::assets::icon;
use crate::style;
use crate::style::readable;
use crate::ui::icon_button;
use crate::widgets;

const LIMIT: usize = 3;
const APPEAR: Duration = Duration::from_millis(160);
const LIFETIME: Duration = Duration::from_secs(8);
const WIDTH: f32 = 380.;
const IMAGE: Size<f32> = Size { width: 350., height: 120. };

type Act = Rc<dyn Fn(Event, &mut App)>;
type Quiet = Rc<dyn Fn() -> bool>;

pub struct Cards {
    open: RefCell<Vec<Open>>,
    /// The rooms whose card is being made; one read meanwhile gets none.
    pending: RefCell<HashSet<String>>,
    act: Act,
    quiet: Quiet,
    polling: Cell<bool>,
}

#[derive(Clone)]
struct Open {
    window: AnyWindowHandle,
    card: Entity<Card>,
}

struct Card {
    cards: Weak<Cards>,
    incoming: Incoming,
    photo: Option<Arc<RenderImage>>,
    image: Option<Arc<RenderImage>>,
    reply: Entity<InputState>,
    editing: bool,
    hover: bool,
    deadline: Instant,
}

/// A picture of our local cache; never a remote address.
fn load(uri: Option<String>) -> Option<Arc<RenderImage>> {
    let path = url::Url::parse(&uri?).ok()?.to_file_path().ok()?;
    crate::media::decode(&std::fs::read(path).ok()?, IMAGE.width as u32 * 2)
}

impl Cards {
    pub fn new(act: Act, quiet: Quiet) -> Rc<Self> {
        Rc::new(Cards { open: RefCell::default(), pending: RefCell::default(), act, quiet, polling: Cell::new(false) })
    }

    fn room(&self, room: &str, cx: &App) -> Option<Open> {
        self.open.borrow().iter().find(|open| open.card.read(cx).incoming.rid == room).cloned()
    }

    fn forget(&self, card: &Entity<Card>) {
        self.open.borrow_mut().retain(|open| open.card != *card);
    }

    /// `fallback` runs when no card can show it.
    pub fn show(
        self: &Rc<Self>,
        incoming: &Incoming,
        pictures: &Pictures,
        fallback: impl FnOnce(&mut App) + 'static,
        cx: &mut App,
    ) {
        self.pending.borrow_mut().insert(incoming.rid.clone());
        let (this, incoming, files) = (self.clone(), incoming.clone(), pictures.clone());
        cx.spawn(async move |cx| {
            let (photo, image) = on_tokio(async move { (load(files.avatar), load(files.image)) }).await;
            cx.update(|cx| this.make(incoming, photo, image, Box::new(fallback), cx));
        })
        .detach();
    }

    fn make(
        self: &Rc<Self>,
        incoming: Incoming,
        photo: Option<Arc<RenderImage>>,
        image: Option<Arc<RenderImage>>,
        fallback: Box<dyn FnOnce(&mut App)>,
        cx: &mut App,
    ) {
        if self.room(&incoming.rid, cx).is_none() && self.open.borrow().len() >= LIMIT {
            let oldest = self.open.borrow().iter().find(|open| !open.card.read(cx).editing).cloned();
            let Some(oldest) = oldest else { return fallback(cx) };
            self.dismiss(&oldest.card, cx);
        }
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(WIDTH), px(180.)), cx))),
            titlebar: None,
            focus: false,
            // `notification_place` shows it once it knows where it goes.
            show: !cfg!(windows),
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            app_id: Some(rv_desktop::APP_ID.to_owned()),
            ..Default::default()
        };
        let cards = Rc::downgrade(self);
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title("RocketVibe");
            #[cfg(windows)]
            rv_native::notification_prepare(crate::background::handle(window));
            cx.new(|cx| Card::new(cards, incoming, photo, image, window, cx))
        });
        let this = self.clone();
        cx.spawn(async move |cx| {
            let opened = opening.await;
            cx.update(|cx| match opened {
                Ok((window, card)) => this.opened(Open { window, card }, fallback, cx),
                Err(error) => {
                    eprintln!("No notification card: {error}");
                    fallback(cx);
                }
            });
        })
        .detach();
    }

    fn opened(self: &Rc<Self>, open: Open, fallback: Box<dyn FnOnce(&mut App)>, cx: &mut App) {
        let room = open.card.read(cx).incoming.rid.clone();
        if !self.pending.borrow_mut().remove(&room) {
            return close(&open, cx);
        }
        // A reply being typed stays when its room receives another message.
        let previous = self.room(&room, cx);
        if let Some(previous) = &previous {
            let (old, readable) = (previous.card.read(cx), open.card.read(cx).incoming.body.is_some());
            let draft = (old.editing && readable).then(|| old.reply.read(cx).value());
            let focused = draft.is_some()
                && previous.window.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false);
            if let Some(draft) = draft {
                let _ = open.window.update(cx, |_, window, cx| {
                    open.card.update(cx, |card, cx| card.resume(draft, focused, window, cx));
                });
            }
            self.forget(&previous.card);
        }
        self.open.borrow_mut().push(open.clone());
        if !self.fit(Some(&open.card), cx) {
            self.forget(&open.card);
            close(&open, cx);
            if let Some(previous) = previous {
                self.open.borrow_mut().push(previous);
                self.arrange(cx);
            }
            return fallback(cx);
        }
        if let Some(previous) = previous {
            close(&previous, cx);
        }
        self.poll(cx);
    }

    /// The cards one above the other, the newest at the bottom; false when
    /// they do not fit on the screen.
    #[cfg(windows)]
    fn arrange(&self, cx: &mut App) -> bool {
        let open: Vec<_> = self.open.borrow().iter().rev().cloned().collect();
        let handles: Vec<_> = open
            .iter()
            .filter_map(|open| open.window.update(cx, |_, window, _| crate::background::handle(window)).ok())
            .collect();
        rv_native::notification_place(&handles)
    }

    #[cfg(not(windows))]
    fn arrange(&self, _: &mut App) -> bool {
        true
    }

    fn fit(&self, newest: Option<&Entity<Card>>, cx: &mut App) -> bool {
        while !self.arrange(cx) {
            let spare = |open: &&Open| !open.card.read(cx).editing && newest != Some(&open.card);
            let oldest = self.open.borrow().iter().find(spare).cloned();
            let Some(oldest) = oldest else { return false };
            self.dismiss(&oldest.card, cx);
        }
        true
    }

    /// Takes the cards away once their time is over, or all of them once the
    /// system goes quiet.
    fn poll(self: &Rc<Self>, cx: &mut App) {
        if self.polling.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                let Some(this) = weak.upgrade() else { return };
                if this.open.borrow().is_empty() {
                    return this.polling.set(false);
                }
                cx.update(|cx| {
                    if (this.quiet)() {
                        return this.clear(cx);
                    }
                    let over = |open: &&Open| open.card.read(cx).over();
                    let over: Vec<_> = this.open.borrow().iter().filter(over).cloned().collect();
                    over.iter().for_each(|open| this.dismiss(&open.card, cx));
                });
            }
        })
        .detach();
    }

    pub fn clear(&self, cx: &mut App) {
        self.pending.borrow_mut().clear();
        for open in self.open.take() {
            close(&open, cx);
        }
    }

    pub fn withdraw(&self, room: &str, cx: &mut App) {
        self.pending.borrow_mut().remove(room);
        if let Some(open) = self.room(room, cx) {
            self.dismiss(&open.card, cx);
        }
    }

    fn dismiss(&self, card: &Entity<Card>, cx: &mut App) {
        let found = self.open.borrow().iter().find(|open| open.card == *card).cloned();
        self.forget(card);
        if let Some(open) = found {
            close(&open, cx);
        }
        self.arrange(cx);
    }
}

/// Later, as the click that closes a card still runs in its window.
fn close(open: &Open, cx: &mut App) {
    let window = open.window;
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    });
}

impl Card {
    fn new(
        cards: Weak<Cards>,
        incoming: Incoming,
        photo: Option<Arc<RenderImage>>,
        image: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let reply = cx.new(|cx| InputState::new(window, cx).placeholder(t("notify.reply_placeholder")));
        cx.subscribe_in(&reply, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { .. } => this.send(cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        let image = image.filter(|_| incoming.body.is_some());
        let deadline = Instant::now() + LIFETIME;
        Card { cards, incoming, photo, image, reply, editing: false, hover: false, deadline }
    }

    fn over(&self) -> bool {
        !self.hover && !self.editing && Instant::now() >= self.deadline
    }

    /// A test has no destination; an encrypted message no reply.
    fn answerable(&self) -> bool {
        !self.incoming.rid.is_empty() && self.incoming.body.is_some()
    }

    fn resume(&mut self, draft: SharedString, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = true;
        self.reply.update(cx, |reply, cx| reply.set_value(draft, window, cx));
        if focus {
            self.focus(window, cx);
        }
        cx.notify();
    }

    fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        rv_native::notification_focus(crate::background::handle(window));
        self.reply.update(cx, |reply, cx| reply.focus(window, cx));
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        if let Some(cards) = self.cards.upgrade() {
            let card = cx.entity();
            cx.defer(move |cx| cards.dismiss(&card, cx));
        }
    }

    fn emit(&mut self, event: Event, cx: &mut Context<Self>) {
        self.dismiss(cx);
        if let Some(act) = self.cards.upgrade().map(|cards| cards.act.clone()) {
            cx.defer(move |cx| act(event, cx));
        }
    }

    fn target(&self) -> (String, String) {
        (self.incoming.rid.clone(), self.incoming.id.clone())
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        if self.incoming.rid.is_empty() {
            return self.dismiss(cx);
        }
        let (room, message) = self.target();
        self.emit(Event::Open { room, message }, cx);
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = !self.editing;
        self.deadline = Instant::now() + LIFETIME;
        if self.editing {
            self.focus(window, cx);
        }
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.reply.read(cx).value().to_string();
        if !text.trim().is_empty() {
            let (room, message) = self.target();
            self.emit(Event::Reply { room, message, text }, cx);
        }
    }

    fn react(&mut self, shortcode: &str, cx: &mut Context<Self>) {
        let (room, message) = self.target();
        self.emit(Event::React { room, message, shortcode: shortcode.to_owned() }, cx);
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let (room, message) = self.target();
        self.emit(Event::MarkRead { room, message }, cx);
    }

    /// The window takes the height of what it shows.
    fn measure(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let cards = self.cards.clone();
        let card = cx.entity();
        canvas(
            move |bounds, window, cx| {
                let wanted = size(px(WIDTH), bounds.size.height.ceil());
                if (window.viewport_size().height - wanted.height).abs() < px(1.) {
                    return;
                }
                window.defer(cx, move |window, cx| {
                    window.resize(wanted);
                    if let Some(cards) = cards.upgrade() {
                        cx.defer(move |cx| {
                            cards.fit(Some(&card), cx);
                        });
                    }
                });
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn heading(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let close = icon_button("dismiss", IconName::X, t("notify.dismiss")).small();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(img(crate::assets::app_picture()).size(px(22.)))
            .child(
                div()
                    .flex_1()
                    .font_family(style::DISPLAY)
                    .font_weight(style::BLACK)
                    .text_size(px(16.))
                    .text_color(rgb(0xFF9BC6))
                    .child(readable("RocketVibe")),
            )
            .child(close.on_click(cx.listener(|this, _, _, cx| this.dismiss(cx))))
    }

    fn message(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let incoming = &self.incoming;
        let room = if incoming.direct { t("notify.direct").to_owned() } else { format!("#{}", incoming.room_name) };
        let glyph = widgets::initial(&incoming.author);
        let photo = widgets::tile(&incoming.author, glyph, widgets::TileSize::Room, false, self.photo.clone());
        let body = incoming.body.clone().unwrap_or_else(|| t("message.encrypted").to_owned());
        div()
            .id("open")
            .role(Role::Button)
            .aria_label(t("notify.open"))
            .cursor_pointer()
            .flex()
            .gap(px(12.))
            .py(px(4.))
            .px(px(6.))
            .rounded(px(12.))
            .hover(|button| button.bg(style::alpha(0xFFFFFF, 0.05)))
            .on_click(cx.listener(|this, _, _, cx| this.open(cx)))
            .child(photo.rounded_full())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().truncate().text_size(px(12.)).text_color(rgb(0xAFA8C8)).child(readable(room)))
                    .child(div().truncate().font_weight(style::BOLD).child(readable(incoming.author.clone())))
                    .child(div().line_clamp(3).text_ellipsis().child(readable(body))),
            )
    }

    fn actions(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // Vibez accounts route their actions by notification key: open and reply only.
        let quick = !self.incoming.rid.starts_with("rv-native:");
        let reply = Button::new("reply").ghost().label(t("notify.reply"));
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(reply.on_click(cx.listener(|this, _, window, cx| this.edit(window, cx))))
            .when(quick, |row| {
                let reactions = rv_native::QUICK_REACTIONS.iter().map(|(glyph, code)| {
                    let button = Button::new(*code).ghost().label(*glyph).tooltip(*code);
                    button.on_click(cx.listener(|this, _, _, cx| this.react(code, cx)))
                });
                let read = Button::new("read").ghost().label(t("notify.read"));
                row.children(reactions.collect::<Vec<_>>())
                    .child(div().flex_1())
                    .child(read.on_click(cx.listener(|this, _, _, cx| this.read(cx))))
            })
    }

    fn field(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let empty = self.reply.read(cx).value().trim().is_empty();
        let send = Button::new("send").primary().icon(icon(IconName::Send)).tooltip(t("notify.reply")).disabled(empty);
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().child(Input::new(&self.reply).aria_label(t("notify.reply_placeholder"))))
            .child(send.on_click(cx.listener(|this, _, _, cx| this.send(cx))))
    }
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picture = self.image.clone().map(|image| {
            let (width, height) = (px(IMAGE.width), px(IMAGE.height));
            img(image).w(width).h(height).rounded(px(12.)).object_fit(ObjectFit::Cover)
        });
        let card = div()
            .id("card")
            .role(Role::Alert)
            .relative()
            .w(px(WIDTH))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .pt(px(16.))
            .rounded(px(20.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(0x514064))
            .bg(style::gradient(145., 0x201B36, 0x100F1F))
            .font_family(style::SANS)
            .text_size(px(14.))
            .text_color(rgb(style::TEXT))
            .child(div().absolute().top_0().left_0().right_0().h(px(3.)).bg(rgb(style::PINK)))
            .child(self.measure(cx))
            .child(self.heading(cx))
            .child(self.message(cx))
            .children(picture)
            .when(self.answerable(), |card| card.child(self.actions(cx)))
            .when(self.editing && self.answerable(), |card| card.child(self.field(cx)))
            .on_hover(cx.listener(|this, over: &bool, _, _| {
                this.hover = *over;
                this.deadline = Instant::now() + LIFETIME;
            }));
        div()
            .size_full()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.dismiss(cx);
                }
            }))
            .child(card.with_animation("appear", Animation::new(APPEAR), |card, shown| card.opacity(shown)))
    }
}
