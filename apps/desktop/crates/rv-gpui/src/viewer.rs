//! Pictures seen large: zoom, the next and the previous one, copy, save and
//! open elsewhere.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::component::WindowExt;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::media::ImageAttachment;
use rv_desktop::i18n::{t, tf};

use crate::markdown_view::paint_picture;
use crate::media::{self, Provider};
use crate::pictures::title;
use crate::style;
use crate::style::readable;
use crate::ui::{self, MenuItem, Tasks, icon_button};

/// One step of zoom, and the most there is, from the picture whole in its room.
pub(crate) const STEP: f32 = 1.25;
pub(crate) const MOST: f32 = 12.;
/// How often a picture on screen is checked to be still allowed.
const WATCH: u64 = 500;

pub fn focused(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains("ImageViewer"))
}

pub struct Viewer {
    provider: Provider,
    images: Vec<ImageAttachment>,
    at: usize,
    zoom: f32,
    /// From the middle of the room to the middle of the picture.
    pan: Point<Pixels>,
    room: Rc<Cell<Bounds<Pixels>>>,
    /// Where the pointer went down, and the pan then.
    pressed: Option<(Point<Pixels>, Point<Pixels>)>,
    dialog: Option<DialogId>,
    focus: FocusHandle,
}

/// Opens the viewer on the picture `at` of `images`.
pub fn open(provider: Provider, images: Vec<ImageAttachment>, at: usize, window: &mut Window, cx: &mut App) {
    if at >= images.len() {
        return;
    }
    let viewer = cx.new(|cx| Viewer {
        provider,
        images,
        at,
        zoom: 1.,
        pan: Point::default(),
        room: Rc::default(),
        pressed: None,
        dialog: None,
        focus: cx.focus_handle(),
    });
    let shown = viewer.clone();
    let id = window.open_dialog(cx, move |dialog, window, cx| {
        let space = window.viewport_size();
        let across = (space.width - px(48.)).max(px(0.));
        let down = (space.height - px(150.)).max(px(100.));
        dialog
            .title(div().w_full().px(px(24.)).truncate().text_center().child(readable(shown.read(cx).heading())))
            .w(across)
            .centered()
            .overlay_closable(true)
            .child(div().w_full().h(down).child(shown.clone()))
    });
    viewer.update(cx, |viewer, cx| {
        viewer.dialog = Some(id);
        viewer.watch(window, cx);
    });
    window.defer(cx, move |window, cx| {
        let focus = viewer.read(cx).focus.clone();
        focus.focus(window, cx);
    });
}

impl Viewer {
    fn heading(&self) -> String {
        match self.images.len() {
            1 => title(&self.images[0]),
            count => format!("{} / {count}", self.at + 1),
        }
    }

    fn source(&self) -> &str {
        &self.images[self.at].source
    }

    fn file_name(&self) -> String {
        let name = title(&self.images[self.at]).trim().replace(['/', '\\'], "_");
        if name.to_lowercase().ends_with(".png") { name } else { format!("{name}.png") }
    }

    /// Closes once the picture may not be seen any more.
    fn watch(&mut self, window: &Window, cx: &mut Context<Self>) {
        cx.work_in(
            window,
            async { tokio::time::sleep(std::time::Duration::from_millis(WATCH)).await },
            |this: &mut Self, (), window, cx| {
                if this.provider.current(this.source()) {
                    this.watch(window, cx);
                } else if let Some(dialog) = this.dialog.take() {
                    window.close_dialog_by_id(dialog, cx);
                }
            },
        );
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let to = if forward { self.at + 1 } else { self.at.wrapping_sub(1) };
        if to < self.images.len() {
            self.at = to;
            self.zoom = 1.;
            self.pan = Point::default();
            self.pressed = None;
            cx.notify();
        }
    }

    /// Zooms by `by` around `at`, a point of the window (the middle without one).
    fn zoom(&mut self, by: f32, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let to = (self.zoom * by).clamp(1., MOST);
        let middle = self.room.get().center();
        self.pan = zoomed(self.pan, at.unwrap_or(middle) - middle, to / self.zoom);
        self.zoom = to;
        cx.notify();
    }

    fn copy(&mut self, window: &Window, cx: &mut Context<Self>) {
        let picture = media::png(self.provider.clone(), self.source().to_owned());
        cx.work_in(window, picture, |_, png, window, cx| match png {
            Some(png) => crate::clipboard::copy_picture(png, cx),
            None => ui::toast(t("actions.save_failed"), window, cx),
        });
    }

    fn save(&mut self, window: &Window, cx: &mut Context<Self>) {
        let name = self.file_name();
        let fallback = media::download_path(&name);
        let folder = fallback.parent().map(ToOwned::to_owned).unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&folder, Some(&name));
        let picture = media::png(self.provider.clone(), self.source().to_owned());
        cx.spawn_in(window, async move |this, cx| {
            // Without a file chooser on this system, in the downloads.
            let path = match chosen.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                _ => fallback,
            };
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let written = async move { tokio::fs::write(path, picture.await?).await.ok() };
            let saved = rv_desktop::on_tokio(written).await.is_some();
            let _ = this.update_in(cx, |_, window, cx| {
                let said =
                    if saved { tf("file.saved", &[("name", &name)]) } else { t("actions.save_failed").to_owned() };
                ui::toast(said, window, cx);
            });
        })
        .detach();
    }

    fn open_elsewhere(&mut self, window: &Window, cx: &mut Context<Self>) {
        let path = gstreamer::glib::user_cache_dir().join("rocket-vibe-rs").join("viewer").join(self.file_name());
        let (picture, to) = (media::png(self.provider.clone(), self.source().to_owned()), path.clone());
        let written = async move {
            tokio::fs::create_dir_all(to.parent()?).await.ok()?;
            tokio::fs::write(&to, picture.await?).await.ok()
        };
        cx.work_in(window, written, move |_, written, window, cx| {
            if written.is_none() {
                return ui::toast(t("actions.save_failed"), window, cx);
            }
            crate::links::open_file(path, cx, |_, _, _| {});
        });
    }

    fn menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let item = |name, label, run: fn(&mut Self, &Window, &mut Context<Self>)| {
            let this = cx.weak_entity();
            MenuItem::new(name, label, move |window, cx| {
                let _ = this.update(cx, |this, cx| run(this, window, cx));
            })
        };
        let items = vec![
            item(IconName::Copy, t("viewer.copy"), Self::copy),
            item(IconName::Download, t("viewer.save"), Self::save),
            item(IconName::ExternalLink, t("viewer.open"), Self::open_elsewhere),
        ];
        ui::menu(at, items, window, cx);
    }

    fn released(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((down, _)) = self.pressed.take() else { return };
        let still = (at - down).magnitude() < 4.;
        let picture = media::image(&self.provider, self.source(), window, cx);
        let beside = picture.is_none_or(|p| !placed(self.room.get(), p.size(0), self.zoom, self.pan).contains(&at));
        if still
            && beside
            && let Some(dialog) = self.dialog.take()
        {
            window.close_dialog_by_id(dialog, cx);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "left" => self.step(false, cx),
            "right" => self.step(true, cx),
            key => {
                let layout = format!("{} {}", cx.keyboard_layout().id(), cx.keyboard_layout().name());
                match crate::keys::zoom(key, &layout) {
                    Some(Some(true)) => self.zoom(STEP, None, cx),
                    Some(Some(false)) => self.zoom(1. / STEP, None, cx),
                    Some(None) => self.zoom(1. / MOST, None, cx),
                    None => return,
                }
            }
        }
        cx.stop_propagation();
    }
}

/// Fit the whole picture at zoom 1, then keep the pan within its edges.
pub(crate) fn placed(room: Bounds<Pixels>, real: Size<DevicePixels>, zoom: f32, pan: Point<Pixels>) -> Bounds<Pixels> {
    let (width, height) = (real.width.0.max(1) as f32, real.height.0.max(1) as f32);
    let whole = (f32::from(room.size.width) / width).min(f32::from(room.size.height) / height);
    let drawn = size(px(width * whole * zoom), px(height * whole * zoom));
    let held = |pan: Pixels, drawn: Pixels, room: Pixels| {
        let most = ((drawn - room) / 2.).max(px(0.));
        pan.clamp(-most, most)
    };
    let pan = point(held(pan.x, drawn.width, room.size.width), held(pan.y, drawn.height, room.size.height));
    Bounds::centered_at(room.center() + pan, drawn)
}

/// The pan after a zoom by `by` that leaves in place what is under `at`, from the middle.
pub(crate) fn zoomed(pan: Point<Pixels>, at: Point<Pixels>, by: f32) -> Point<Pixels> {
    at - (at - pan) * by
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let source = self.source().to_owned();
        let picture = media::image(&self.provider, &source, window, cx);
        if let Some(picture) = &picture {
            // The pan as it is held, so the next move starts from what is seen.
            let room = self.room.get();
            self.pan = placed(room, picture.size(0), self.zoom, self.pan).center() - room.center();
        }
        let (zoom, pan, room, waiting) = (self.zoom, self.pan, self.room.clone(), picture.is_none());
        let stage = div()
            .id("stage")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .cursor(if zoom > 1. { CursorStyle::OpenHand } else { CursorStyle::Arrow })
            .child(
                canvas(
                    move |bounds, _, _| room.set(bounds),
                    move |bounds, (), window, cx| {
                        if let Some(picture) = &picture {
                            paint_picture(placed(bounds, picture.size(0), zoom, pan), picture, window, cx);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .when(waiting, |stage| {
                stage.flex().items_center().justify_center().child(gpui_kit::component::spinner::Spinner::new())
            })
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let turned = event.delta.pixel_delta(px(20.)).y;
                if turned != px(0.) {
                    this.zoom(if turned > px(0.) { STEP } else { 1. / STEP }, Some(event.position), cx);
                }
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        this.pressed = None;
                        this.zoom(if this.zoom > 1. { 1. / MOST } else { 3. }, Some(event.position), cx);
                    } else {
                        this.pressed = Some((event.position, this.pan));
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if let Some((down, pan)) = this.pressed.filter(|_| event.dragging()) {
                    this.pan = pan + (event.position - down);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| this.released(event.position, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| this.menu(event.position, window, cx)),
            );
        let several = self.images.len() > 1;
        let (first, last) = (self.at == 0, self.at + 1 == self.images.len());
        let bar = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_color(rgb(style::TITLE))
            .when(several, |bar| {
                bar.child(
                    icon_button("previous", IconName::ChevronLeft, t("viewer.previous"))
                        .disabled(first)
                        .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
                )
                .child(
                    icon_button("next", IconName::ChevronRight, t("viewer.next"))
                        .disabled(last)
                        .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(style::MUTED))
                        .child(readable(title(&self.images[self.at]))),
                )
            })
            .child(div().flex_1())
            .child(
                icon_button("zoom-out", IconName::Minus, t("viewer.zoom_out"))
                    .disabled(zoom <= 1.)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom(1. / STEP, None, cx))),
            )
            .child(div().w(px(56.)).text_center().text_sm().child(format!("{:.0}%", zoom * 100.)))
            .child(
                icon_button("zoom-in", IconName::Plus, t("viewer.zoom_in"))
                    .disabled(zoom >= MOST)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom(STEP, None, cx))),
            )
            .child(
                icon_button("fit", IconName::Maximize, t("viewer.fit"))
                    .disabled(zoom <= 1.)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom(1. / MOST, None, cx))),
            )
            .child(div().flex_1())
            .child(
                icon_button("copy", IconName::Copy, t("viewer.copy"))
                    .on_click(cx.listener(|this, _, window, cx| this.copy(window, cx))),
            )
            .child(
                icon_button("save", IconName::Download, t("viewer.save"))
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            )
            .child(
                icon_button("open", IconName::ExternalLink, t("viewer.open"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_elsewhere(window, cx))),
            );
        div()
            .id("viewer")
            .key_context("ImageViewer")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(stage)
            .child(bar)
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn room() -> Bounds<Pixels> {
        Bounds::new(point(px(100.), px(50.)), size(px(400.), px(200.)))
    }

    #[test]
    fn both_large_and_small_pictures_fit_the_room() {
        let wide = placed(room(), size(DevicePixels(800), DevicePixels(200)), 1., Point::default());
        assert_eq!(wide, Bounds::new(point(px(100.), px(100.)), size(px(400.), px(100.))));
        let small = placed(room(), size(DevicePixels(40), DevicePixels(20)), 1., Point::default());
        assert_eq!(small, room());
        assert_eq!(small.center(), room().center());
    }

    #[test]
    fn a_small_portrait_zooms_from_fit_and_pans_only_on_the_overflowing_axis() {
        let portrait = size(DevicePixels(20), DevicePixels(40));
        let enlarged = placed(room(), portrait, 3., point(px(150.), px(900.)));
        assert_eq!(enlarged.size, size(px(300.), px(600.)));
        assert_eq!(enlarged.center().x, room().center().x);
        assert_eq!(enlarged.top(), room().top());
        let reset = placed(room(), portrait, 1., enlarged.center() - room().center());
        assert_eq!(reset.size, size(px(100.), px(200.)));
        assert_eq!(reset.center(), room().center());
    }

    #[test]
    fn a_zoomed_picture_never_leaves_its_room() {
        let real = size(DevicePixels(400), DevicePixels(200));
        let far = placed(room(), real, 2., point(px(1000.), px(-1000.)));
        assert_eq!(far.left(), room().left());
        assert_eq!(far.bottom(), room().bottom());
    }

    #[test]
    fn a_zoomed_share_stays_in_bounds_when_the_presenter_resizes_the_window() {
        let zoom = 3.;
        let pan = point(px(700.), px(-900.));
        let wide = placed(room(), size(DevicePixels(1600), DevicePixels(400)), zoom, pan);
        assert_eq!(wide.left(), room().left());
        assert_eq!(wide.bottom(), room().bottom());
        let next = placed(room(), size(DevicePixels(400), DevicePixels(1600)), zoom, wide.center() - room().center());
        assert_eq!(next.center().x, room().center().x);
        assert_eq!(next.center().y, wide.center().y);
    }

    #[test]
    fn a_zoom_keeps_what_is_under_the_pointer() {
        let at = point(px(30.), px(-10.));
        let pan = zoomed(Point::default(), at, 2.);
        assert_eq!(pan, point(px(-30.), px(10.)));
        assert_eq!(zoomed(pan, at, 0.5), Point::default());
    }
}
