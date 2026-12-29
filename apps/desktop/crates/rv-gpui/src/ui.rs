//! What every screen shares: work off the main thread, toasts, dialogs,
//! menus and popovers. A click outside any of them closes it.

use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{Dialog, DialogFooter, DialogId};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Sizable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_desktop::i18n::t;
use rv_desktop::on_tokio;

use crate::assets::icon;
use crate::style::Sans;
use crate::style::{self, fs, readable};

/// Runs a future on tokio, then hands its answer to the view on the main
/// thread. Nothing runs once the view is gone.
pub trait Tasks<T> {
    fn work<F, R>(&mut self, future: F, done: impl FnOnce(&mut T, R, &mut Context<T>) + 'static)
    where
        F: Future<Output = R> + Send + 'static,
        R: Send + 'static;

    /// The same, with the window the work was asked from.
    fn work_in<F, R>(
        &mut self,
        window: &Window,
        future: F,
        done: impl FnOnce(&mut T, R, &mut Window, &mut Context<T>) + 'static,
    ) where
        F: Future<Output = R> + Send + 'static,
        R: Send + 'static;

    /// Runs `done` after `millis`.
    fn later(&mut self, millis: u64, done: impl FnOnce(&mut T, &mut Context<T>) + 'static);
}

impl<T: 'static> Tasks<T> for Context<'_, T> {
    fn work<F, R>(&mut self, future: F, done: impl FnOnce(&mut T, R, &mut Context<T>) + 'static)
    where
        F: Future<Output = R> + Send + 'static,
        R: Send + 'static,
    {
        self.spawn(async move |this, cx| {
            let answer = on_tokio(future).await;
            let _ = this.update(cx, |this, cx| done(this, answer, cx));
        })
        .detach();
    }

    fn work_in<F, R>(
        &mut self,
        window: &Window,
        future: F,
        done: impl FnOnce(&mut T, R, &mut Window, &mut Context<T>) + 'static,
    ) where
        F: Future<Output = R> + Send + 'static,
        R: Send + 'static,
    {
        self.spawn_in(window, async move |this, cx| {
            let answer = on_tokio(future).await;
            let _ = this.update_in(cx, |this, window, cx| done(this, answer, window, cx));
        })
        .detach();
    }

    fn later(&mut self, millis: u64, done: impl FnOnce(&mut T, &mut Context<T>) + 'static) {
        self.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(millis)).await;
            let _ = this.update(cx, done);
        })
        .detach();
    }
}

/// Runs a future on tokio whose answer nobody waits for.
pub fn fire<F>(future: F)
where
    F: Future + Send + 'static,
    F::Output: Send,
{
    rv_desktop::runtime().spawn(async move {
        future.await;
    });
}

/// What a click does, the keyboard does too: Tab reaches it, Enter presses it.
/// The mouse leaves the focus where it was, in the message being written.
pub trait Pressable: Sized {
    fn pressable(self, role: Role) -> Self;
}

impl Pressable for Stateful<Div> {
    fn pressable(self, role: Role) -> Self {
        self.role(role)
            .tab_index(0)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .focus_visible(|it| it.shadow(vec![style::ring()]))
    }
}

pub fn toast(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    let text: SharedString = text.into();
    let told = move |_: &mut Notification, _: &mut Window, _: &mut Context<Notification>| {
        div().text_sm().line_height(rems(1.25)).child(readable(text.clone())).into_any_element()
    };
    window.push_notification(Notification::new().content(told), cx);
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

/// What every dialog has: its title in the middle, itself in the middle of the
/// window, closed by a click outside.
pub fn framed(dialog: Dialog, title: impl Into<SharedString>, width: f32, window: &Window) -> Dialog {
    dialog
        .title(div().w_full().px(px(24.)).text_center().child(readable(title.into())))
        .w(px(width).min(window.viewport_size().width - px(32.)))
        .centered()
        .overlay_closable(true)
}

/// A dialog showing `view`. Escape, its close button and a click outside close it.
pub fn dialog(
    title: impl Into<SharedString>,
    width: f32,
    view: impl Into<AnyView>,
    window: &mut Window,
    cx: &mut App,
) -> DialogId {
    let title = title.into();
    dialog_titled(move |_| title.clone(), width, view, window, cx)
}

/// `dialog`, whose title follows what it shows.
pub fn dialog_titled(
    title: impl Fn(&App) -> SharedString + 'static,
    width: f32,
    view: impl Into<AnyView>,
    window: &mut Window,
    cx: &mut App,
) -> DialogId {
    let view = view.into();
    window.open_dialog(cx, move |dialog, window, cx| {
        let room = window.viewport_size();
        framed(dialog, title(cx), width, window)
            // Enter belongs to the fields of the view.
            .on_ok(|_, _, _| false)
            .child(div().max_h((room.height - px(140.)).max(px(160.))).flex().flex_col().child(view.clone()))
    })
}

pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;
/// Something to do once, later.
pub type Then = Box<dyn FnOnce(&mut App)>;

/// A question with Cancel and `action`; closing it any other way is Cancel.
pub fn confirm(
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    action: impl Into<SharedString>,
    danger: bool,
    run: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let (title, body, action): (SharedString, SharedString, SharedString) = (title.into(), body.into(), action.into());
    let run: Act = Rc::new(run);
    window.open_dialog(cx, move |dialog, window, _| {
        let run = run.clone();
        framed(dialog, title.clone(), 420., window)
            .when(!body.is_empty(), |d| {
                d.child(div().text_size(fs(14.)).text_color(rgb(0xB9B3D6)).child(readable(body.clone())))
            })
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("cancel")
                            .label(t("actions.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("confirm")
                            .label(action.clone())
                            .map(|b| if danger { b.danger() } else { b.primary() })
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                run(window, cx);
                            }),
                    ),
            )
    });
}

/// Something to know, with one button to close it.
pub fn notice(
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    close: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let (title, body, close): (SharedString, SharedString, SharedString) = (title.into(), body.into(), close.into());
    window.open_dialog(cx, move |dialog, window, _| {
        framed(dialog, title.clone(), 420., window)
            .child(div().text_size(fs(14.)).text_color(rgb(0xB9B3D6)).child(readable(body.clone())))
            .footer(
                DialogFooter::new()
                    .child(Button::new("close").label(close.clone()).on_click(|_, window, cx| window.close_dialog(cx))),
            )
    });
}

/// One row of a menu.
#[derive(Clone)]
pub struct MenuItem {
    lead: Option<Rc<dyn Fn() -> AnyElement>>,
    label: SharedString,
    danger: bool,
    disabled: bool,
    heading: bool,
    run: Act,
}

impl MenuItem {
    pub fn new(name: IconName, label: impl Into<SharedString>, run: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self::led(move || icon(name).size(px(16.)).into_any_element(), label, run)
    }

    /// A row led by something else than an icon.
    pub fn led(
        lead: impl Fn() -> AnyElement + 'static,
        label: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        MenuItem {
            lead: Some(Rc::new(lead)),
            label: label.into(),
            danger: false,
            disabled: false,
            heading: false,
            run: Rc::new(run),
        }
    }

    pub fn plain(label: impl Into<SharedString>, run: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        MenuItem { lead: None, label: label.into(), danger: false, disabled: false, heading: false, run: Rc::new(run) }
    }

    pub fn heading(label: impl Into<SharedString>) -> Self {
        MenuItem { heading: true, ..Self::plain(label, |_, _| {}) }
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// The rows of a menu, each closing it before it runs.
pub fn menu_rows(items: &[MenuItem]) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .p(px(4.))
        .children(items.iter().enumerate().map(|(at, item)| {
            if item.heading {
                return div()
                    .px(px(10.))
                    .pt(px(6.))
                    .pb(px(2.))
                    .text_size(fs(12.))
                    .font_weight(style::BOLD)
                    .text_color(rgb(style::MUTED))
                    .child(readable(item.label.clone()))
                    .into_any_element();
            }
            let run = item.run.clone();
            div()
                .id(("menu-item", at))
                .role(Role::MenuItem)
                .aria_label(item.label.clone())
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .text_size(fs(14.))
                .text_color(rgb(if item.danger { style::DANGER } else { style::TITLE }))
                .when(item.disabled, |row| row.opacity(0.5))
                .when(!item.disabled, |row| {
                    row.focusable()
                        .tab_index(0)
                        .focus(|row| row.bg(rgb(style::BORDER)))
                        .cursor_pointer()
                        .hover(|row| row.bg(rgb(style::BORDER)))
                        .on_click(move |_, window, cx| {
                            close_popup(window, cx);
                            run(window, cx);
                        })
                })
                .children(item.lead.as_ref().map(|lead| lead()))
                .child(div().flex_1().min_w_0().child(readable(item.label.clone())))
                .into_any_element()
        }))
        .into_any_element()
}

pub fn menu(at: Point<Pixels>, items: Vec<MenuItem>, window: &mut Window, cx: &mut App) {
    if !items.is_empty() {
        popup(at, Anchor::TopLeft, move |_, _| menu_rows(&items), window, cx);
    }
}

type Build = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Open {
    at: Point<Pixels>,
    corner: Anchor,
    build: Build,
    before: Option<FocusHandle>,
    closed: Option<Act>,
}

/// A menu opened from a dialog stands over it, under the toasts.
const ABOVE_DIALOGS: usize = usize::MAX / 4;

/// The menu or popover open over a window, drawn by the window's own view
/// (`PopupLayer` placed last in it).
pub struct PopupLayer {
    open: Option<Open>,
    motion: Option<Reveal>,
    focus: FocusHandle,
}

pub(crate) struct Reveal {
    shown: bool,
    start: Instant,
    from: f32,
}

impl Reveal {
    pub(crate) fn new(shown: bool, now: Instant) -> Self {
        Self { shown, start: now, from: if shown { 1. } else { 0. } }
    }

    pub(crate) fn progress(&mut self, shown: bool, now: Instant, reduced: bool) -> f32 {
        if reduced {
            *self = Self::new(shown, now);
        }
        let target = if self.shown { 1. } else { 0. };
        let elapsed = now.duration_since(self.start).as_secs_f32();
        let remaining = (1. - elapsed / 0.2).max(0.);
        let position = target + (self.from - target) * remaining.powi(3);
        if self.shown != shown {
            *self = Self { shown, start: now, from: position };
        }
        position
    }
}

#[derive(Default)]
struct Layers(HashMap<WindowId, WeakEntity<PopupLayer>>);

impl Global for Layers {}

impl PopupLayer {
    pub fn new(window: &Window, cx: &mut App) -> Entity<Self> {
        let layer = cx.new(|cx| PopupLayer { open: None, motion: None, focus: cx.focus_handle() });
        let id = window.window_handle().window_id();
        cx.default_global::<Layers>().0.insert(id, layer.downgrade());
        layer
    }

    fn closing(&self) -> bool {
        self.motion.as_ref().is_some_and(|motion| !motion.shown)
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing() {
            return;
        }
        let Some(open) = &mut self.open else { return };
        if self.focus.contains_focused(window, cx)
            && let Some(before) = &open.before
        {
            before.focus(window, cx);
        }
        if let Some(closed) = open.closed.take() {
            window.defer(cx, move |window, cx| closed(window, cx));
        }
        if let Some(motion) = &mut self.motion
            && !cx.reduce_motion()
        {
            motion.progress(false, Instant::now(), false);
        } else {
            self.open = None;
            self.motion = None;
        }
        cx.notify();
    }

    /// Up, Down, Tab, Home and End go through what the popover holds, round
    /// from its last row to its first.
    fn step(&self, key: &str, shift: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let typing = window.has_focused_input(cx);
        match key {
            "down" | "home" | "end" | "up" if typing => return false,
            "up" => window.focus_prev(cx),
            "tab" if shift => window.focus_prev(cx),
            "down" | "tab" => window.focus_next(cx),
            "home" => return self.first(window, cx),
            "end" => return self.last(window, cx),
            _ => return false,
        }
        if self.focus.is_focused(window) || !self.focus.contains_focused(window, cx) {
            match key {
                "up" => return self.last(window, cx),
                "tab" if shift => return self.last(window, cx),
                _ => return self.first(window, cx),
            }
        }
        true
    }

    fn first(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.focus.focus(window, cx);
        window.focus_next(cx);
        if !self.focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
        }
        true
    }

    fn last(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.focus.focus(window, cx);
        let (mut last, mut seen) = (self.focus.clone(), Vec::new());
        loop {
            window.focus_next(cx);
            let Some(next) = window.focused(cx).filter(|_| self.focus.contains_focused(window, cx)) else { break };
            if seen.contains(&next) || next == self.focus {
                break;
            }
            seen.push(next.clone());
            last = next;
        }
        last.focus(window, cx);
        true
    }
}

fn layer(window: &Window, cx: &mut App) -> Option<Entity<PopupLayer>> {
    let id = window.window_handle().window_id();
    cx.default_global::<Layers>().0.get(&id)?.upgrade()
}

/// Opens a popover whose `corner` stands at `at`; it moves to stay in the window.
/// `build` draws its content, again at each frame.
pub fn popup(
    at: Point<Pixels>,
    corner: Anchor,
    build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    popup_closing(at, corner, build, None, window, cx);
}

/// `popup`, with what to run once it is closed, however it closes.
pub fn popup_closing(
    at: Point<Pixels>,
    corner: Anchor,
    build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    closed: Option<Act>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(layer) = layer(window, cx) else { return };
    let before = window.focused(cx);
    layer.update(cx, |layer, cx| {
        layer.close(window, cx);
        layer.motion = None;
        layer.open = Some(Open { at, corner, build: Rc::new(build), before, closed });
        layer.focus.focus(window, cx);
        cx.notify();
    });
    // The press that opened it does not give the focus to what is under it.
    window.prevent_default();
}

pub fn animated_popup(
    at: Point<Pixels>,
    corner: Anchor,
    build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    popup(at, corner, build, window, cx);
    if !cx.reduce_motion()
        && let Some(layer) = layer(window, cx)
    {
        layer.update(cx, |layer, _| {
            let start = Instant::now();
            let mut motion = Reveal::new(false, start);
            motion.progress(true, start, false);
            layer.motion = Some(motion);
        });
    }
}

/// Shows `view` in a popover.
pub fn popover(at: Point<Pixels>, corner: Anchor, view: impl Into<AnyView>, window: &mut Window, cx: &mut App) {
    let view = view.into();
    popup(at, corner, move |_, _| view.clone().into_any_element(), window, cx);
}

pub fn close_popup(window: &mut Window, cx: &mut App) {
    if let Some(layer) = layer(window, cx) {
        layer.update(cx, |layer, cx| layer.close(window, cx));
    }
}

pub fn popup_open(window: &Window, cx: &mut App) -> bool {
    layer(window, cx).is_some_and(|layer| {
        let layer = layer.read(cx);
        layer.open.is_some() && !layer.closing()
    })
}

/// The open popover is drawn again.
pub fn refresh_popup(window: &Window, cx: &mut App) {
    if let Some(layer) = layer(window, cx) {
        layer.update(cx, |_, cx| cx.notify());
    }
}

impl Render for PopupLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let closing = self.closing();
        let opacity =
            self.motion.as_mut().map_or(1., |motion| motion.progress(!closing, Instant::now(), cx.reduce_motion()));
        if closing && opacity <= 0. {
            self.open = None;
            self.motion = None;
        } else if closing || opacity < 1. {
            window.request_animation_frame();
        }
        let Some(open) = &self.open else { return div().into_any_element() };
        let (at, corner, build) = (open.at, open.corner, open.build.clone());
        let content = build(window, cx);
        deferred(
            div().absolute().inset_0().occlude().child(
                anchored().position(at).anchor(corner).snap_to_window_with_margin(px(8.)).child(
                    div()
                        .id("popup")
                        .opacity(opacity)
                        .when(!closing, |panel| panel.track_focus(&self.focus))
                        .occlude()
                        .min_w(px(180.))
                        .rounded(px(14.))
                        .bg(rgb(style::CARD))
                        .border_1()
                        .border_color(rgb(style::BORDER))
                        .shadow_lg()
                        .sans()
                        .text_color(rgb(style::TITLE))
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "escape" {
                                cx.stop_propagation();
                                this.close(window, cx);
                            } else if this.step(&event.keystroke.key, event.keystroke.modifiers.shift, window, cx) {
                                cx.stop_propagation();
                            }
                        }))
                        .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.close(window, cx);
                        }))
                        .child(content)
                        .when(closing, |panel| panel.child(div().absolute().inset_0().occlude())),
                ),
            ),
        )
        .with_priority(ABOVE_DIALOGS)
        .into_any_element()
    }
}

/// A flat button showing an icon.
pub fn icon_button(id: impl Into<ElementId>, name: IconName, tooltip: impl Into<SharedString>) -> Button {
    let tooltip: SharedString = tooltip.into();
    Button::new(id).ghost().compact().icon(icon(name)).tooltip(tooltip)
}

/// An icon button of a header bar: an 18 px icon in a 32 px target.
pub fn header_button(id: impl Into<ElementId>, name: IconName, tooltip: impl Into<SharedString>) -> Button {
    icon_button(id, name, tooltip).with_size(px(24.)).size(px(32.))
}

/// The pink-to-violet button of a card or a form row.
pub fn action_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .h(px(28.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded_full()
        .bg(style::accent_gradient(135.))
        .text_size(fs(14.))
        .text_color(rgb(style::INK))
        .font_weight(style::BLACK)
        .cursor_pointer()
        .hover(|b| b.opacity(0.88))
        .child(readable(label))
}

/// A button turned off while `busy`.
pub fn busy(button: Button, busy: bool) -> Button {
    button.disabled(busy).loading(busy)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Reveal;

    #[test]
    fn rail_and_popup_reverse_without_jumping_and_respect_reduced_motion() {
        let start = Instant::now();
        let mut slide = Reveal::new(false, start);
        assert_eq!(slide.progress(true, start, false), 0.);
        let halfway = start + Duration::from_millis(100);
        let width = slide.progress(true, halfway, false);
        assert!(width > 0. && width < 1.);
        assert_eq!(slide.progress(false, halfway, false), width);
        let end = halfway + Duration::from_millis(210);
        assert_eq!(slide.progress(false, end, false), 0.);
        assert_eq!(slide.progress(true, end, true), 1.);
        assert_eq!(slide.progress(false, end, true), 0.);
    }
}
